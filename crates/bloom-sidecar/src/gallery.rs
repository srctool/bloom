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
use bloom_core::walk::{MediaKind, WalkEvent, WalkOptions, walk_with};
use croft_protocol::{ErrorCode, RpcError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use srctool_sprout::Context;
use tokio::sync::mpsc;

use crate::Config;

/// The host only delivers topics that start with the sprout's id, so the protocol's
/// `bloom.index.progress` is published under it.
const PROGRESS_TOPIC: &str = "srctool.bloom.index.progress";
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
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

async fn publish(ctx: &Context, payload: Value) {
    let event = json!({ "topic": PROGRESS_TOPIC, "payload": payload });
    // Progress is advisory: a host that refuses it doesn't stop anything.
    let _: Result<Value, RpcError> = ctx.client.call("events.publish", &event).await;
}

#[derive(Default)]
struct State {
    next: u64,
    current: Option<Arc<Open>>,
}

pub struct Gallery {
    config: Config,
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
            config,
            state: Mutex::default(),
        }
    }

    /// The folder `root` names, which must stay inside the project: a view mustn't make the
    /// sidecar read elsewhere.
    fn folder(&self, root: &str) -> Result<PathBuf, RpcError> {
        let project = self.config.project.as_deref().ok_or_else(|| {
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
                }
                state.next += 1;
                let open = Arc::new(Open {
                    id: state.next.to_string(),
                    index: Mutex::new(Index::new(&root)),
                    root,
                    replaced: AtomicBool::new(false),
                    walked: AtomicBool::new(false),
                    filters: Mutex::default(),
                });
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
            tokio::spawn(async move { publish(&ctx, done).await });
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
        let project = self.config.project.as_deref().ok_or_else(unknown)?;
        let parts: Option<Vec<&str>> = path
            .strip_prefix(project)
            .map_err(|_| unknown())?
            .components()
            .map(|part| part.as_os_str().to_str())
            .collect();
        parts.map(|parts| parts.join("/")).ok_or_else(|| {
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

/// Walks on a thread of its own, publishing progress now and then and once at the end.
fn start_walk(ctx: Context, open: Arc<Open>) {
    let (progress, mut published) = mpsc::unbounded_channel::<Value>();
    tokio::spawn(async move {
        while let Some(payload) = published.recv().await {
            publish(&ctx, payload).await;
        }
    });
    std::thread::spawn(move || {
        let report = |done: bool| {
            let mut ids = vec![(open.id.clone(), Query::default())];
            ids.extend(lock(&open.filters).kept.iter().cloned());
            for (id, query) in ids {
                let _ = progress.send(open.progress(&id, &query, done));
            }
        };
        let mut last = Instant::now();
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
            if last.elapsed() >= PROGRESS_EVERY {
                report(false);
                last = Instant::now();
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
