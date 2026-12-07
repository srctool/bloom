// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! The thumbnail queue behind `bloom.thumbs` (FR-4, NFR-1).
//!
//! A view asks for what it shows, visible items first, then a margin; scrolling makes a new
//! request. So the newest request is served first, each in the order it asked, and older ones
//! resume when it's done. A cancelled request starts nothing more and reports nothing more.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use super::{ThumbError, ThumbSize, cached};
use crate::cache::Cache;
use crate::index::ItemId;

/// Identifies one request, for cancelling it (the protocol's `streamId`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RequestId(pub u64);

/// What the queue reports, for the view's stream.
#[derive(Debug, Clone)]
pub enum Event {
    Thumb {
        request: RequestId,
        id: ItemId,
        result: Result<Arc<Vec<u8>>, ThumbError>,
    },
    /// Every item of the request has been reported.
    Finished { request: RequestId },
}

/// Workers used unless told otherwise: more of them mostly adds memory (NFR-5).
pub fn default_workers() -> usize {
    std::thread::available_parallelism().map_or(2, |cores| cores.get().min(4))
}

struct Request {
    id: RequestId,
    size: ThumbSize,
    pending: VecDeque<(ItemId, PathBuf)>,
    running: usize,
}

#[derive(Default)]
struct State {
    /// Oldest first. A cancelled or finished request is no longer here.
    requests: Vec<Request>,
    next: u64,
    closed: bool,
}

type Report = Box<dyn Fn(Event) + Send + Sync>;

struct Shared {
    state: Mutex<State>,
    work: Condvar,
    /// Called with the state locked, so that once `cancel` returns nothing more is reported.
    /// It must only pass the event on, never call back into the queue.
    report: Report,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        // Every update leaves the state consistent, so a poisoned lock is still usable.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The next job: from the newest request that has one. `None` once the queue is closed.
    fn take(&self) -> Option<(RequestId, ThumbSize, ItemId, PathBuf)> {
        let mut state = self.lock();
        loop {
            if state.closed {
                return None;
            }
            let job = state.requests.iter_mut().rev().find_map(|request| {
                let (id, path) = request.pending.pop_front()?;
                request.running += 1;
                Some((request.id, request.size, id, path))
            });
            if job.is_some() {
                return job;
            }
            state = self
                .work
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn done(&self, request: RequestId, id: ItemId, result: Result<Arc<Vec<u8>>, ThumbError>) {
        let mut state = self.lock();
        let Some(index) = state.requests.iter().position(|r| r.id == request) else {
            return; // cancelled while it ran
        };
        (self.report)(Event::Thumb {
            request,
            id,
            result,
        });
        let entry = &mut state.requests[index];
        entry.running -= 1;
        if entry.running == 0 && entry.pending.is_empty() {
            state.requests.remove(index);
            (self.report)(Event::Finished { request });
        }
    }
}

/// Worker threads making thumbnails in priority order. Dropping it stops them.
pub struct ThumbQueue {
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
}

impl ThumbQueue {
    /// A queue that makes thumbnails through `cache`.
    pub fn new(
        cache: Arc<Cache>,
        workers: usize,
        report: impl Fn(Event) + Send + Sync + 'static,
    ) -> Self {
        Self::with_maker(
            workers,
            move |path, size| cached(&cache, path, size),
            report,
        )
    }

    /// A queue with its own way of making a thumbnail.
    pub fn with_maker(
        workers: usize,
        make: impl Fn(&Path, ThumbSize) -> Result<Arc<Vec<u8>>, ThumbError> + Send + Sync + 'static,
        report: impl Fn(Event) + Send + Sync + 'static,
    ) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            work: Condvar::new(),
            report: Box::new(report),
        });
        let make = Arc::new(make);
        let workers = (0..workers.max(1))
            .map(|_| {
                let (shared, make) = (shared.clone(), make.clone());
                std::thread::spawn(move || {
                    while let Some((request, size, id, path)) = shared.take() {
                        let result = make(&path, size);
                        shared.done(request, id, result);
                    }
                })
            })
            .collect();
        Self { shared, workers }
    }

    /// Asks for thumbnails, most wanted first.
    pub fn request(&self, items: Vec<(ItemId, PathBuf)>, size: ThumbSize) -> RequestId {
        self.request_with_failed(items, Vec::new(), size)
    }

    /// Like [`request`](Self::request), for a caller that already knows some of the ids it was
    /// asked for have no file: they're reported as failed in the same request.
    pub fn request_with_failed(
        &self,
        items: Vec<(ItemId, PathBuf)>,
        failed: Vec<ItemId>,
        size: ThumbSize,
    ) -> RequestId {
        let mut state = self.shared.lock();
        state.next += 1;
        let id = RequestId(state.next);
        for item in failed {
            (self.shared.report)(Event::Thumb {
                request: id,
                id: item,
                result: Err(ThumbError::Io {
                    message: "the file isn't in the folder".to_owned(),
                }),
            });
        }
        if items.is_empty() {
            (self.shared.report)(Event::Finished { request: id });
        } else {
            state.requests.push(Request {
                id,
                size,
                pending: items.into(),
                running: 0,
            });
            self.shared.work.notify_all();
        }
        id
    }

    /// Drops what's left of a request. Unknown or finished requests are ignored.
    pub fn cancel(&self, request: RequestId) {
        self.shared.lock().requests.retain(|r| r.id != request);
    }
}

impl Drop for ThumbQueue {
    fn drop(&mut self) {
        {
            let mut state = self.shared.lock();
            state.closed = true;
            state.requests.clear();
        }
        self.shared.work.notify_all();
        for worker in self.workers.drain(..) {
            // A panicked worker has nothing left to clean up.
            let _ = worker.join();
        }
    }
}
