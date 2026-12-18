// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `bloom.thumbs` and `bloom.thumbs.cancel` (FR-4, NFR-1) over `bloom-core`'s queue.
//!
//! The protocol delivers thumbnails as a stream. The host doesn't serve `streams` yet, so until
//! it does each stream's thumbnails are published as events, a few at a time, as base64.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bloom_core::cache::{Cache, DEFAULT_MAX_BYTES};
use bloom_core::index::ItemId;
use bloom_core::thumbs::{Event, RequestId, ThumbQueue, ThumbSize, default_workers};
use croft_protocol::{ErrorCode, RpcError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use srctool_sprout::Context;
use tokio::sync::{OnceCell, mpsc};

use crate::gallery::{error, lock};

const TOPIC: &str = "srctool.bloom.thumbs";
/// Most ids one request may name: more than a screen and its margins.
const MAX_IDS: usize = 500;
/// Thumbnails per event, and how long one waits for company.
const BATCH: usize = 8;
const LINGER: Duration = Duration::from_millis(30);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThumbsParams {
    pub index_id: String,
    ids: Vec<String>,
    size: u8,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThumbsResult {
    stream_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CancelParams {
    stream_id: String,
}

/// Streams still being delivered. A cancelled one is removed, and nothing more is sent for it.
type Active = Arc<Mutex<HashSet<RequestId>>>;

struct Running {
    queue: ThumbQueue,
    active: Active,
}

/// The queue, started on the first request, once the host has said where the cache goes.
#[derive(Default)]
pub struct Thumbs {
    running: OnceCell<Running>,
}

impl Thumbs {
    async fn running(&self, ctx: &Context) -> Result<&Running, RpcError> {
        self.running
            .get_or_try_init(|| async {
                let folder = cache_folder(ctx).await?;
                let cache = Cache::open(&folder.join("thumbs"), DEFAULT_MAX_BYTES)
                    .map_err(|failed| error(ErrorCode::InternalError, failed.to_string()))?;
                let (events, received) = mpsc::unbounded_channel();
                let active = Active::default();
                tokio::spawn(deliver(ctx.clone(), received, active.clone()));
                let queue = ThumbQueue::new(Arc::new(cache), default_workers(), move |event| {
                    // Only passes it on: the queue calls this with its lock held.
                    let _ = events.send(event);
                });
                Ok(Running { queue, active })
            })
            .await
    }

    /// Queues thumbnails for `items`; ids the index doesn't know come back as failed.
    pub async fn request(
        &self,
        ctx: &Context,
        params: &ThumbsParams,
        items: impl FnOnce(&[ItemId]) -> Result<Vec<Option<PathBuf>>, RpcError>,
    ) -> Result<ThumbsResult, RpcError> {
        let size = ThumbSize::from_step(params.size)
            .ok_or_else(|| error(ErrorCode::InvalidParams, "`size` is 1 to 5."))?;
        if params.ids.len() > MAX_IDS {
            return Err(error(ErrorCode::InvalidParams, "Too many ids."));
        }
        let ids: Vec<ItemId> = params.ids.iter().cloned().map(ItemId::from).collect();
        let paths = items(&ids)?;
        let running = self.running(ctx).await?;

        let mut jobs = Vec::new();
        let mut unknown = Vec::new();
        for (id, path) in ids.into_iter().zip(paths) {
            match path {
                Some(path) => jobs.push((id, path)),
                None => unknown.push(id),
            }
        }
        // Held while queueing, so delivery can't see a thumbnail of a stream it doesn't know.
        let mut active = lock(&running.active);
        // An unknown id is a file that's gone; its tile shows the same placeholder.
        let request = running.queue.request_with_failed(jobs, unknown, size);
        active.insert(request);
        Ok(ThumbsResult {
            stream_id: request.0.to_string(),
        })
    }

    pub fn cancel(&self, params: &CancelParams) {
        let (Some(running), Ok(number)) = (self.running.get(), params.stream_id.parse()) else {
            return;
        };
        let request = RequestId(number);
        lock(&running.active).remove(&request);
        running.queue.cancel(request);
    }

    /// Drops every stream, when the folder they belong to is replaced.
    pub fn cancel_all(&self) {
        if let Some(running) = self.running.get() {
            for request in lock(&running.active).drain() {
                running.queue.cancel(request);
            }
        }
    }
}

/// The host's cache folder for this sprout. Croft doesn't serve it yet, so until it does the
/// thumbnails go under the system's temporary folder: still outside the project (BL-1).
async fn cache_folder(ctx: &Context) -> Result<PathBuf, RpcError> {
    let answer: Value = match ctx.client.call("storage.cachePath", &json!({})).await {
        Ok(answer) => answer,
        Err(refused) if refused.code == ErrorCode::MethodNotFound => {
            return Ok(std::env::temp_dir().join("bloom-preview-cache"));
        }
        Err(refused) => return Err(refused),
    };
    answer["path"]
        .as_str()
        .map(PathBuf::from)
        .ok_or_else(|| error(ErrorCode::InternalError, "The host gave no cache folder."))
}

fn entry(event: Event) -> Option<(RequestId, Option<Value>)> {
    Some(match event {
        Event::Thumb {
            request,
            id,
            result,
        } => {
            let thumb = match result {
                Ok(webp) => json!({ "id": id.as_str(), "webp": STANDARD.encode(webp.as_slice()) }),
                Err(failed) => json!({ "id": id.as_str(), "error": failed.code() }),
            };
            (request, Some(thumb))
        }
        Event::Finished { request } => (request, None),
    })
}

/// Publishes what the queue reports, gathering a stream's thumbnails into small batches.
async fn deliver(ctx: Context, mut events: mpsc::UnboundedReceiver<Event>, active: Active) {
    let mut batch: Vec<Value> = Vec::new();
    let mut stream: Option<RequestId> = None;
    loop {
        let next = if batch.is_empty() {
            events.recv().await
        } else {
            match tokio::time::timeout(LINGER, events.recv()).await {
                Ok(next) => next,
                Err(_) => {
                    if let Some(request) = stream {
                        publish(&ctx, &active, request, &mut batch, false).await;
                    }
                    continue;
                }
            }
        };
        let Some((request, thumb)) = next.and_then(entry) else {
            return;
        };
        // A batch belongs to one stream.
        if let Some(previous) = stream.filter(|previous| *previous != request)
            && !batch.is_empty()
        {
            publish(&ctx, &active, previous, &mut batch, false).await;
        }
        stream = Some(request);
        match thumb {
            Some(thumb) => {
                batch.push(thumb);
                if batch.len() >= BATCH {
                    publish(&ctx, &active, request, &mut batch, false).await;
                }
            }
            None => publish(&ctx, &active, request, &mut batch, true).await,
        }
    }
}

async fn publish(
    ctx: &Context,
    active: &Active,
    request: RequestId,
    batch: &mut Vec<Value>,
    done: bool,
) {
    let thumbs = std::mem::take(batch);
    let wanted = if done {
        lock(active).remove(&request)
    } else {
        lock(active).contains(&request)
    };
    if !wanted {
        return;
    }
    let payload = json!({ "streamId": request.0.to_string(), "thumbs": thumbs, "done": done });
    let event = json!({ "topic": TOPIC, "payload": payload });
    // The view asks again for what it still lacks; a lost event doesn't stop the rest.
    let _: Result<Value, RpcError> = ctx.client.call("events.publish", &event).await;
}
