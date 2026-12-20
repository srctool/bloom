// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! The thumbnail queue behind `bloom.thumbs` and `bloom.thumbs.cancel` (FR-4, NFR-1): the
//! newest request first, each in the order the view asked, and nothing after a cancel.

#![allow(clippy::unwrap_used)] // helpers outside #[test] functions

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use bloom_core::cache::Cache;
use bloom_core::index::ItemId;
use bloom_core::thumbs::{Event, ThumbError, ThumbQueue, ThumbSize, default_workers};

const SOON: Duration = Duration::from_secs(10);

fn jobs(names: &[&str]) -> Vec<(ItemId, PathBuf)> {
    names
        .iter()
        .map(|name| (ItemId::from((*name).to_owned()), PathBuf::from(name)))
        .collect()
}

/// A queue with one worker that reports each job it starts and waits to be let go.
struct Gated {
    // Fields drop in this order: closing `go` first releases a job the queue's drop would
    // otherwise wait on for ever, as when a test fails half way.
    go: Sender<()>,
    queue: ThumbQueue,
    events: Receiver<Event>,
    started: Receiver<String>,
}

fn gated() -> Gated {
    let (event_tx, events) = mpsc::channel();
    let (started_tx, started) = mpsc::channel();
    let (go, go_rx) = mpsc::channel::<()>();
    let go_rx = std::sync::Mutex::new(go_rx);
    let queue = ThumbQueue::with_maker(
        1,
        move |path: &Path, _| {
            let name = path.display().to_string();
            started_tx.send(name.clone()).unwrap();
            // A closed channel lets the job through, so dropping the queue can't hang.
            let _ = go_rx.lock().unwrap().recv();
            if name == "bad" {
                Err(ThumbError::Decode {
                    reason: "bad".into(),
                })
            } else {
                Ok(Arc::new(name.into_bytes()))
            }
        },
        move |event| {
            let _ = event_tx.send(event);
        },
    );
    Gated {
        queue,
        events,
        started,
        go,
    }
}

impl Gated {
    fn started(&self) -> String {
        self.started.recv_timeout(SOON).unwrap()
    }

    fn finish_one(&self) -> Event {
        self.go.send(()).unwrap();
        self.event()
    }

    fn event(&self) -> Event {
        self.events.recv_timeout(SOON).unwrap()
    }
}

fn thumb_name(event: &Event) -> &str {
    match event {
        Event::Thumb { id, .. } => id.as_str(),
        Event::Finished { .. } => panic!("finished early"),
    }
}

#[test]
fn fr4_every_item_arrives_in_the_order_asked_then_the_request_finishes() {
    let g = gated();
    let request = g.queue.request(jobs(&["a", "bad", "c"]), ThumbSize::M);
    for name in ["a", "bad", "c"] {
        assert_eq!(g.started(), name);
        let event = g.finish_one();
        let Event::Thumb {
            request: from,
            id,
            result,
        } = event
        else {
            panic!("{event:?}");
        };
        assert_eq!((from, id.as_str()), (request, name));
        match result {
            Ok(bytes) => assert_eq!(*bytes, name.as_bytes()),
            Err(error) => assert_eq!((name, error.code()), ("bad", "bloom-thumb-decode-failed")),
        }
    }
    assert!(matches!(g.event(), Event::Finished { request: done } if done == request));
}

#[test]
fn nfr1_a_newer_request_jumps_the_queue() {
    let g = gated();
    g.queue
        .request(jobs(&["old1", "old2", "old3"]), ThumbSize::M);
    assert_eq!(g.started(), "old1");
    // The user scrolled: what's visible now comes before what's left of the earlier request.
    g.queue.request(jobs(&["new1", "new2"]), ThumbSize::M);
    assert_eq!(thumb_name(&g.finish_one()), "old1");
    for name in ["new1", "new2"] {
        assert_eq!(g.started(), name);
        assert_eq!(thumb_name(&g.finish_one()), name);
    }
    assert!(matches!(g.event(), Event::Finished { .. }));
    assert_eq!(g.started(), "old2");
}

#[test]
fn fr4_nothing_arrives_after_a_cancel() {
    let g = gated();
    let first = g.queue.request(jobs(&["a", "b", "c"]), ThumbSize::M);
    assert_eq!(g.started(), "a");
    g.queue.cancel(first);
    let second = g.queue.request(jobs(&["d"]), ThumbSize::M);
    // `a` was already running: it finishes silently, and `b` and `c` never start.
    g.go.send(()).unwrap();
    assert_eq!(g.started(), "d");
    assert_eq!(thumb_name(&g.finish_one()), "d");
    assert!(matches!(g.event(), Event::Finished { request } if request == second));
    assert!(g.events.recv_timeout(Duration::from_millis(50)).is_err());
    g.queue.cancel(first); // cancelling twice, or a finished request, is harmless
    g.queue.cancel(second);
}

#[test]
fn fr4_an_empty_request_finishes_at_once() {
    let g = gated();
    let request = g.queue.request(Vec::new(), ThumbSize::M);
    assert!(matches!(g.event(), Event::Finished { request: done } if done == request));
}

#[test]
fn fr4_dropping_the_queue_stops_it() {
    let g = gated();
    g.queue.request(jobs(&["a", "b", "c"]), ThumbSize::M);
    assert_eq!(g.started(), "a");
    let Gated {
        queue, go, started, ..
    } = g;
    drop(go);
    drop(queue); // waits for the running job; the rest are dropped
    assert!(started.try_iter().count() <= 2);
}

#[test]
fn nfr1_thumbnails_come_from_the_cache_through_the_queue() {
    let project = tempfile::tempdir().unwrap();
    let store = tempfile::tempdir().unwrap();
    let path = project.path().join("a.png");
    image::RgbImage::new(300, 200).save(&path).unwrap();
    let cache = Arc::new(Cache::open(store.path(), 1 << 20).unwrap());
    let (tx, events) = mpsc::channel();
    let queue = ThumbQueue::new(cache.clone(), default_workers(), move |event| {
        let _ = tx.send(event);
    });
    queue.request(vec![(ItemId::from("a".to_owned()), path)], ThumbSize::XS);
    let Event::Thumb { result, .. } = events.recv_timeout(SOON).unwrap() else {
        panic!("no thumbnail");
    };
    assert_eq!(cache.size(), result.unwrap().len() as u64);
}

#[test]
fn nfr5_at_most_four_workers_by_default() {
    assert!((1..=4).contains(&default_workers()));
}
