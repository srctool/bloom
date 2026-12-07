// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! The open folder: `bloom.open` walks it on its own thread, `bloom.items` and
//! `bloom.position` read the index while it fills (FR-1).

use std::ops::ControlFlow;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use bloom_core::index::{Index, Item, ItemId};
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
            mtime: item
                .modified
                .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                .and_then(|since| u64::try_from(since.as_millis()).ok())
                .unwrap_or(0),
        }
    }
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
        let filtered = params.filter.as_deref().is_some_and(|f| f != "all")
            || params.name_filter.is_some_and(|name| !name.is_empty());
        if filtered {
            return Err(error(
                ErrorCode::NotAvailable,
                "Filters aren't available yet.",
            ));
        }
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
                });
                start_walk(ctx, open.clone());
                state.current = Some(open.clone());
                open
            }
        };
        let index = lock(&open.index);
        Ok(OpenResult {
            index_id: open.id.clone(),
            sections: index
                .sections()
                .into_iter()
                .map(|s| Section {
                    path: s.path,
                    count: s.count,
                })
                .collect(),
            total: index.len(),
        })
    }

    /// Where the files of `ids` are; `None` for an id the index doesn't hold.
    pub fn paths(&self, index_id: &str, ids: &[ItemId]) -> Result<Vec<Option<PathBuf>>, RpcError> {
        let open = self.current(index_id)?;
        let index = lock(&open.index);
        Ok(ids
            .iter()
            .map(|id| index.get(id).map(|item| item.path.clone()))
            .collect())
    }

    fn current(&self, index_id: &str) -> Result<Arc<Open>, RpcError> {
        lock(&self.state)
            .current
            .clone()
            .filter(|open| open.id == index_id)
            .ok_or_else(|| error(ErrorCode::NotFound, "That index isn't open."))
    }

    pub fn items(&self, params: ItemsParams) -> Result<ItemsResult, RpcError> {
        let open = self.current(&params.index_id)?;
        let items = lock(&open.index)
            .items(params.from, params.count.min(MAX_ITEMS))
            .into_iter()
            .map(WireItem::from)
            .collect();
        Ok(ItemsResult { items })
    }

    pub fn position(&self, params: PositionParams) -> Result<PositionResult, RpcError> {
        let open = self.current(&params.index_id)?;
        let index = lock(&open.index)
            .position(&ItemId::from(params.id))
            .ok_or_else(|| error(ErrorCode::NotFound, "That item isn't in the index."))?;
        Ok(PositionResult { index })
    }
}

/// Walks on a thread of its own, publishing progress now and then and once at the end.
fn start_walk(ctx: Context, open: Arc<Open>) {
    let (progress, mut published) = mpsc::unbounded_channel::<Value>();
    tokio::spawn(async move {
        while let Some(payload) = published.recv().await {
            let event = json!({ "topic": PROGRESS_TOPIC, "payload": payload });
            // Progress is advisory: a host that refuses it doesn't stop the walk.
            let _: Result<Value, RpcError> = ctx.client.call("events.publish", &event).await;
        }
    });
    std::thread::spawn(move || {
        let report = |done: bool| {
            let found = lock(&open.index).len();
            let _ = progress.send(json!({ "indexId": open.id, "found": found, "done": done }));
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
            report(true);
        }
    });
}
