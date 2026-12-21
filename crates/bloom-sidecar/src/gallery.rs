// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! The open folder: `bloom.open` walks it on its own thread, `bloom.items` and
//! `bloom.position` read the index while it fills (FR-1).

use std::ops::ControlFlow;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use bloom_core::index::{Index, Item, ItemId, Query};
use bloom_core::walk::{MediaKind, WalkEvent, WalkOptions, walk_changed, walk_with};
use croft_protocol::{ErrorCode, RpcError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use srctool_sprout::Context;
use tokio::sync::mpsc;

use crate::{Config, watch};

/// The host only delivers topics that start with the sprout's id, so the protocol's
/// `bloom.index.progress` is published under it.
const PROGRESS_TOPIC: &str = "srctool.bloom.index.progress";
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
/// The first report comes sooner: the walk lists the open folder's own files first (#110), and
/// the view shows its first screen from that report instead of waiting out a whole interval.
const FIRST_PROGRESS: Duration = Duration::from_millis(20);
/// Notices arriving this close together are read once.
const SETTLE: Duration = Duration::from_millis(100);
pub const CHANGED_TOPIC: &str = "srctool.bloom.index.changed";
/// Most items one `bloom.items` returns, well inside the 16 MiB frame limit.
const MAX_ITEMS: usize = 1000;
/// Filtered indexes kept besides the whole one, the least recently asked for dropped first:
/// typing a name filter makes one per pause.
const MAX_FILTERS: usize = 4;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenParams {
    root: String,
    filter: Option<String>,
    name_filter: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenResult {
    index_id: String,
    sections: Vec<Section>,
    total: usize,
}

#[derive(Serialize)]
struct Section {
    path: String,
    count: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ItemsParams {
    index_id: String,
    from: usize,
    count: usize,
}

#[derive(Serialize)]
pub struct ItemsResult {
    items: Vec<WireItem>,
}

#[derive(Serialize)]
struct WireItem {
    id: String,
    section: String,
    name: String,
    kind: &'static str,
    size: u64,
    mtime: u64,
}

impl From<&Item> for WireItem {
    fn from(item: &Item) -> Self {
        Self {
            id: item.id.as_str().to_owned(),
            section: item.section.clone(),
            name: item.name.clone(),
            kind: match item.kind {
                MediaKind::Image => "image",
                MediaKind::Video => "video",
                MediaKind::Audio => "audio",
            },
            size: item.size,
            mtime: item.modified.and_then(millis).unwrap_or(0),
        }
    }
}

/// A time as the protocol writes it: milliseconds since 1970.
pub(crate) fn millis(time: SystemTime) -> Option<u64> {
    let since = time.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    u64::try_from(since.as_millis()).ok()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PositionParams {
    index_id: String,
    id: String,
}

#[derive(Serialize)]
pub struct PositionResult {
    index: usize,
}

struct Open {
    id: String,
    root: PathBuf,
    index: Mutex<Index>,
    /// Set when another folder replaces this one; its walk stops.
    replaced: AtomicBool,
    walked: AtomicBool,
    filters: Mutex<Filters>,
    /// What the host says changed; no paths means everything.
    changes: mpsc::UnboundedSender<Vec<PathBuf>>,
    /// The host's watch on this folder.
    watch: Mutex<Option<String>>,
}

/// The filtered indexes of the open folder. Each has its own id, so one view filtering doesn't
/// change what another reads.
#[derive(Default)]
struct Filters {
    next: u64,
    /// Least recently asked for first.
    kept: Vec<(String, Query)>,
}

impl Open {
    fn id_for(&self, query: &Query) -> String {
        if query.is_all() {
            return self.id.clone();
        }
        let mut filters = lock(&self.filters);
        let entry = match filters.kept.iter().position(|(_, kept)| kept == query) {
            Some(at) => filters.kept.remove(at),
            None => {
                filters.next += 1;
                (format!("{}.{}", self.id, filters.next), query.clone())
            }
        };
        let id = entry.0.clone();
        filters.kept.push(entry);
        if filters.kept.len() > MAX_FILTERS {
            filters.kept.remove(0);
        }
        id
    }

    fn query_of(&self, index_id: &str) -> Option<Query> {
        if index_id == self.id {
            return Some(Query::default());
        }
        let filters = lock(&self.filters);
        let found = filters.kept.iter().find(|(id, _)| id == index_id);
        found.map(|(_, query)| query.clone())
    }

    /// Every index id that views may be reading, with its filter.
    fn ids(&self) -> Vec<(String, Query)> {
        let mut ids = vec![(self.id.clone(), Query::default())];
        ids.extend(lock(&self.filters).kept.iter().cloned());
        ids
    }

    /// Reads what is at `changed` now, and says what that means for each index.
    fn update(&self, changed: &[PathBuf]) -> Vec<Value> {
        let mut files = Vec::new();
        let mut issues = Vec::new();
        let walked = walk_changed(&self.root, &WalkOptions::default(), changed, |event| {
            match event {
                WalkEvent::File(file) => files.push(file),
                WalkEvent::Issue(issue) => issues.push(issue),
            }
            ControlFlow::Continue(())
        });
        // A folder that has gone has nothing left in it.
        let changed = if walked.is_err() { &[] } else { changed };
        let ids = self.ids();
        let mut index = lock(&self.index);
        let change = index.apply(changed, files, &issues);
        if change.is_empty() {
            return Vec::new();
        }
        let mut events = Vec::new();
        for (index_id, query) in ids {
            let seen = |id: &ItemId| index.get(id).filter(|item| query.matches(item));
            let mut added: Vec<WireItem> = change
                .added
                .iter()
                .filter_map(|id| seen(id).map(WireItem::from))
                .collect();
            let mut removed: Vec<&str> = change
                .removed
                .iter()
                .filter(|item| query.matches(item))
                .map(|item| item.id.as_str())
                .collect();
            let mut renamed = Vec::new();
            for (old, id) in &change.renamed {
                // A new name can bring a file into a name filter or take it out.
                match (query.matches(old), seen(id)) {
                    (true, Some(new)) => {
                        renamed.push(json!({ "id": id.as_str(), "name": new.name }));
                    }
                    (false, Some(new)) => added.push(WireItem::from(new)),
                    (true, None) => removed.push(old.id.as_str()),
                    (false, None) => {}
                }
            }
            if !(added.is_empty() && removed.is_empty() && renamed.is_empty()) {
                events.push(json!({
                    "indexId": index_id,
                    "added": added,
                    "removed": removed,
                    "renamed": renamed,
                }));
            }
        }
        events
    }

    fn progress(&self, index_id: &str, query: &Query, done: bool) -> Value {
        let found = lock(&self.index).len_matching(query);
        json!({ "indexId": index_id, "found": found, "done": done })
    }
}

fn query(filter: Option<&str>, name: Option<&str>) -> Result<Query, RpcError> {
    let kind = match filter {
        None | Some("all") => None,
        Some("images") => Some(MediaKind::Image),
        Some("videos") => Some(MediaKind::Video),
        Some("audio") => Some(MediaKind::Audio),
        Some(other) => {
            return Err(error(
                ErrorCode::InvalidParams,
                format!("There's no filter {other}."),
            ));
        }
    };
    Ok(Query::new(kind, name.unwrap_or_default()))
}

pub(crate) async fn publish(ctx: &Context, topic: &str, payload: Value) {
    let event = json!({ "topic": topic, "payload": payload });
    // Events are advisory: a host that refuses one doesn't stop anything.
    let _: Result<Value, RpcError> = ctx.client.call("events.publish", &event).await;
}

#[derive(Default)]
struct State {
    next: u64,
    current: Option<Arc<Open>>,
}

pub struct Gallery {
    /// The project's folder; the host is asked for it unless the config fixes it.
    project: Mutex<Option<PathBuf>>,
    state: Mutex<State>,
}

/// Every update leaves the data consistent, so a poisoned lock is still usable.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn error(code: ErrorCode, message: impl Into<String>) -> RpcError {
    RpcError::with_message(code, message)
}

impl Gallery {
    pub fn new(config: Config) -> Self {
        Self {
            project: Mutex::new(config.project),
            state: Mutex::default(),
        }
    }

    pub fn set_project(&self, folder: PathBuf) {
        *lock(&self.project) = Some(folder);
    }

    fn project(&self) -> Option<PathBuf> {
        lock(&self.project).clone()
    }

    /// The folder `root` names, which must stay inside the project: a view mustn't make the
    /// sidecar read elsewhere.
    fn folder(&self, root: &str) -> Result<PathBuf, RpcError> {
        let project = self.project().ok_or_else(|| {
            error(
                ErrorCode::NotAvailable,
                "Bloom doesn't know the project's folder.",
            )
        })?;
        let outside = || {
            error(
                ErrorCode::InvalidParams,
                "The folder must be in the project.",
            )
        };
        let relative: PathBuf = Path::new(root)
            .components()
            .filter(|c| *c != Component::CurDir)
            .map(|c| match c {
                Component::Normal(name) => Ok(name),
                _ => Err(outside()),
            })
            .collect::<Result<_, _>>()?;
        let folder = project.join(relative);
        let missing = |_| error(ErrorCode::NotFound, format!("There's no folder {root}."));
        // Resolving links catches one that leads out of the project.
        let real = folder.canonicalize().map_err(missing)?;
        if !real.starts_with(project.canonicalize().map_err(missing)?) {
            return Err(outside());
        }
        if !real.is_dir() {
            return Err(error(
                ErrorCode::NotFound,
                format!("{root} isn't a folder."),
            ));
        }
        Ok(folder)
    }

    /// Starts walking a folder, or returns the index already open on it.
    pub fn open(
        &self,
        ctx: Context,
        params: OpenParams,
        replaced: impl FnOnce(),
    ) -> Result<OpenResult, RpcError> {
        let query = query(params.filter.as_deref(), params.name_filter.as_deref())?;
        let root = self.folder(&params.root)?;
        let mut state = lock(&self.state);
        let open = match &state.current {
            Some(open) if open.root == root => open.clone(),
            _ => {
                if let Some(old) = &state.current {
                    old.replaced.store(true, Ordering::Relaxed);
                    replaced();
                    unwatch(ctx.clone(), old.clone());
                }
                state.next += 1;
                let (changes, changed) = mpsc::unbounded_channel();
                let open = Arc::new(Open {
                    id: state.next.to_string(),
                    index: Mutex::new(Index::new(&root)),
                    root,
                    replaced: AtomicBool::new(false),
                    walked: AtomicBool::new(false),
                    filters: Mutex::default(),
                    changes,
                    watch: Mutex::default(),
                });
                // Watching starts before the walk, so nothing slips between them.
                start_updates(ctx.clone(), &open, changed);
                self.start_watch(ctx.clone(), open.clone());
                start_walk(ctx.clone(), open.clone());
                state.current = Some(open.clone());
                open
            }
        };
        // Kept before `walked` is read, so a walk ending now reports to this id either here or
        // from its own thread.
        let index_id = open.id_for(&query);
        if open.walked.load(Ordering::SeqCst) {
            // Whoever opens now was too late for the walk's last event.
            let done = open.progress(&index_id, &query, true);
            tokio::spawn(async move { publish(&ctx, PROGRESS_TOPIC, done).await });
        }
        let index = lock(&open.index);
        Ok(OpenResult {
            index_id,
            sections: index
                .sections_matching(&query)
                .into_iter()
                .map(|s| Section {
                    path: s.path,
                    count: s.count,
                })
                .collect(),
            total: index.len_matching(&query),
        })
    }

    fn start_watch(&self, ctx: Context, open: Arc<Open>) {
        let Some(folder) = self.project().and_then(|p| below(&p, &open.root)) else {
            return;
        };
        tokio::spawn(async move {
            match watch::start(&ctx, &folder).await {
                Ok(id) => {
                    *lock(&open.watch) = Some(id);
                    // Another folder may have been opened while the host answered.
                    if open.replaced.load(Ordering::SeqCst) {
                        unwatch(ctx, open);
                    }
                }
                Err(refused) => eprintln!("bloom-sidecar: no watching: {refused:?}"),
            }
        });
    }

    /// `fs.changed`: reads the named paths again, if they are in the open folder.
    pub fn changed(&self, params: &Value) {
        let (Some(project), Some(open)) = (self.project(), self.opened()) else {
            return;
        };
        let named: Vec<PathBuf> = params["paths"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|uri| watch::path(&project, uri.as_str()?))
            .collect();
        // A host may name only where a renamed file went, not where it was.
        if params["kind"] == json!("renamed") && named.len() < 2 {
            self.rescan();
            return;
        }
        if named.iter().any(|path| open.root.starts_with(path)) {
            self.rescan();
            return;
        }
        let inside: Vec<PathBuf> = named
            .into_iter()
            .filter(|path| {
                // Hidden files are never listed, and `.git` alone would be a constant stream.
                path.strip_prefix(&open.root).is_ok_and(|below| {
                    !below
                        .components()
                        .any(|part| part.as_os_str().as_encoded_bytes().starts_with(b"."))
                })
            })
            .collect();
        if !inside.is_empty() {
            let _ = open.changes.send(inside);
        }
    }

    pub fn rescan(&self) {
        if let Some(open) = self.opened() {
            let _ = open.changes.send(Vec::new());
        }
    }

    fn opened(&self) -> Option<Arc<Open>> {
        lock(&self.state).current.clone()
    }

    /// Where the files of `ids` are; `None` for an id the index doesn't hold.
    pub fn paths(&self, index_id: &str, ids: &[ItemId]) -> Result<Vec<Option<PathBuf>>, RpcError> {
        let (open, _) = self.current(index_id)?;
        let index = lock(&open.index);
        Ok(ids
            .iter()
            .map(|id| index.get(id).map(|item| item.path.clone()))
            .collect())
    }

    /// The file of `id` as its path below the project, with `/` on every OS: what the host's
    /// addresses are made of.
    pub fn in_project(&self, id: &ItemId) -> Result<String, RpcError> {
        let unknown = || error(ErrorCode::NotFound, "That item isn't in the index.");
        let path = self.item(id)?.path;
        let project = self.project().ok_or_else(unknown)?;
        path.strip_prefix(&project).map_err(|_| unknown())?;
        below(&project, &path).ok_or_else(|| {
            error(
                ErrorCode::NotAvailable,
                "The file's name can't be written as an address.",
            )
        })
    }

    /// What the index holds about `id`, whatever filter it was seen through.
    pub fn item(&self, id: &ItemId) -> Result<Item, RpcError> {
        let unknown = || error(ErrorCode::NotFound, "That item isn't in the index.");
        let open = lock(&self.state).current.clone().ok_or_else(unknown)?;
        lock(&open.index).get(id).cloned().ok_or_else(unknown)
    }

    /// The open folder and the filter that `index_id` names.
    fn current(&self, index_id: &str) -> Result<(Arc<Open>, Query), RpcError> {
        lock(&self.state)
            .current
            .clone()
            .and_then(|open| open.query_of(index_id).map(|query| (open, query)))
            .ok_or_else(|| error(ErrorCode::NotFound, "That index isn't open."))
    }

    pub fn items(&self, params: ItemsParams) -> Result<ItemsResult, RpcError> {
        let (open, query) = self.current(&params.index_id)?;
        let items = lock(&open.index)
            .items_matching(&query, params.from, params.count.min(MAX_ITEMS))
            .into_iter()
            .map(WireItem::from)
            .collect();
        Ok(ItemsResult { items })
    }

    pub fn position(&self, params: PositionParams) -> Result<PositionResult, RpcError> {
        let (open, query) = self.current(&params.index_id)?;
        let index = lock(&open.index)
            .position_matching(&query, &ItemId::from(params.id))
            .ok_or_else(|| error(ErrorCode::NotFound, "That item isn't in the index."))?;
        Ok(PositionResult { index })
    }
}

/// `path` as the host writes it: below the project, with `/` on every OS.
fn below(project: &Path, path: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> = path
        .strip_prefix(project)
        .ok()?
        .components()
        .map(|part| part.as_os_str().to_str())
        .collect();
    parts.map(|parts| parts.join("/"))
}

fn unwatch(ctx: Context, open: Arc<Open>) {
    if let Some(id) = lock(&open.watch).take() {
        tokio::spawn(async move { watch::stop(&ctx, &id).await });
    }
}

/// Applies changes one batch at a time, once the walk has ended.
fn start_updates(
    ctx: Context,
    open: &Arc<Open>,
    mut changes: mpsc::UnboundedReceiver<Vec<PathBuf>>,
) {
    // Weak, so a replaced folder is freed and its channel closes.
    let open = Arc::downgrade(open);
    tokio::spawn(async move {
        while let Some(mut paths) = changes.recv().await {
            loop {
                tokio::time::sleep(SETTLE).await;
                match open.upgrade() {
                    Some(open) if open.replaced.load(Ordering::SeqCst) => return,
                    Some(open) if open.walked.load(Ordering::SeqCst) => break,
                    Some(_) => {}
                    None => return,
                }
            }
            while let Ok(more) = changes.try_recv() {
                if paths.is_empty() || more.is_empty() {
                    paths.clear();
                } else {
                    paths.extend(more);
                }
            }
            let Some(open) = open.upgrade() else { return };
            let events = tokio::task::spawn_blocking(move || open.update(&paths)).await;
            for event in events.unwrap_or_default() {
                publish(&ctx, CHANGED_TOPIC, event).await;
            }
        }
    });
}

/// Walks on a thread of its own, publishing progress now and then and once at the end.
fn start_walk(ctx: Context, open: Arc<Open>) {
    let (progress, mut published) = mpsc::unbounded_channel::<Value>();
    tokio::spawn(async move {
        while let Some(payload) = published.recv().await {
            publish(&ctx, PROGRESS_TOPIC, payload).await;
        }
    });
    std::thread::spawn(move || {
        let report = |done: bool| {
            for (id, query) in open.ids() {
                let _ = progress.send(open.progress(&id, &query, done));
            }
        };
        let mut last = Instant::now();
        let mut every = FIRST_PROGRESS;
        let walked = walk_with(&open.root, &WalkOptions::default(), |event| {
            if open.replaced.load(Ordering::Relaxed) {
                return ControlFlow::Break(());
            }
            match event {
                WalkEvent::File(file) => {
                    lock(&open.index).insert(file);
                }
                WalkEvent::Issue(issue) => lock(&open.index).record(&issue),
            }
            if last.elapsed() >= every {
                report(false);
                last = Instant::now();
                every = PROGRESS_EVERY;
            }
            ControlFlow::Continue(())
        });
        if let Err(failed) = walked {
            eprintln!("bloom-sidecar: {failed}");
        }
        if !open.replaced.load(Ordering::Relaxed) {
            open.walked.store(true, Ordering::SeqCst);
            report(true);
        }
    });
}
