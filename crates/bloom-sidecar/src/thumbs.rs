// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `bloom.thumbs` and `bloom.thumbs.cancel` (FR-4, NFR-1) over `bloom-core`'s queue.
//!
//! The protocol delivers thumbnails as a stream. The host doesn't serve `streams` yet, so until
//! it does each stream's thumbnails are published as events, a few at a time, as base64.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bloom_core::cache::{Cache, DEFAULT_MAX_BYTES};
use bloom_core::index::ItemId;
use bloom_core::thumbs::{
    self, Event, RequestId, ThumbError, ThumbQueue, ThumbSize, default_workers,
};
use bloom_core::{audio, video};
use croft_protocol::{ErrorCode, RpcError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use srctool_sprout::Context;
use tokio::sync::mpsc;

use crate::gallery::{error, lock};
use crate::media::active_project;
use crate::process::{Failed, Processes};

const TOPIC: &str = "srctool.bloom.thumbs";
/// Most ids one request may name: more than a screen and its margins.
const MAX_IDS: usize = 500;
/// Thumbnails per event, and how long one waits for company.
const BATCH: usize = 8;
const LINGER: Duration = Duration::from_millis(30);
/// FFmpeg decoding an audio file for its cover or waveform; one that takes longer is on a drive
/// that isn't there.
const AUDIO_WITHIN: Duration = Duration::from_secs(60);
/// FFmpeg seeking to and decoding one frame of a video; the same reasoning.
const VIDEO_WITHIN: Duration = Duration::from_secs(60);
/// Video frames made at once. Each is an FFmpeg process that opens a file and starts a decoder, so
/// a few is plenty (the view's own grab uses two); the queue's workers wait for their turn here.
const VIDEO_AT_ONCE: usize = 2;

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

/// The queue of the project being shown, with the cache folder that is its own. Started on the
/// first request for a project, once the host has said where the cache goes; another project
/// gets another queue and another folder.
#[derive(Default)]
pub struct Thumbs {
    running: Mutex<Option<(String, Arc<Running>)>>,
}

impl Thumbs {
    async fn running(
        &self,
        ctx: &Context,
        processes: &Processes,
    ) -> Result<Arc<Running>, RpcError> {
        let project = active_project(ctx).await?;
        if let Some((id, running)) = &*lock(&self.running)
            && *id == project
        {
            return Ok(running.clone());
        }
        let folder = cache_folder(ctx, &project).await?;
        let cache = Cache::open(&folder, DEFAULT_MAX_BYTES)
            .map_err(|failed| error(ErrorCode::InternalError, failed.to_string()))?;
        let mut current = lock(&self.running);
        // Another request may have started this project's queue while the host answered.
        if let Some((id, running)) = &*current
            && *id == project
        {
            return Ok(running.clone());
        }
        if let Some((_, old)) = current.take() {
            for request in lock(&old.active).drain() {
                old.queue.cancel(request);
            }
        }
        let (events, received) = mpsc::unbounded_channel();
        let active = Active::default();
        tokio::spawn(deliver(ctx.clone(), received, active.clone()));
        // The queue's workers are plain threads; an audio file's picture comes from FFmpeg, which
        // only the host can run, so those block on the runtime for the answer.
        let (handle, owner, programs) = (
            tokio::runtime::Handle::current(),
            ctx.clone(),
            processes.clone(),
        );
        let cache = Arc::new(cache);
        let frames = Arc::new(tokio::sync::Semaphore::new(VIDEO_AT_ONCE));
        let queue = ThumbQueue::with_maker(
            default_workers(),
            move |path, size| {
                if audio::is_audio(path) {
                    return thumbs::cached_by(&cache, path, size, || {
                        handle.block_on(audio_picture(&owner, &programs, path, size.long_edge()))
                    });
                }
                if video::is_video(path) {
                    return thumbs::cached_by(&cache, path, size, || {
                        handle.block_on(video_frame(
                            &owner,
                            &programs,
                            &frames,
                            path,
                            size.long_edge(),
                        ))
                    });
                }
                thumbs::cached(&cache, path, size)
            },
            move |event| {
                // Only passes it on: the queue calls this with its lock held.
                let _ = events.send(event);
            },
        );
        let running = Arc::new(Running { queue, active });
        *current = Some((project, running.clone()));
        Ok(running)
    }

    /// Queues thumbnails for `items`; ids the index doesn't know come back as failed.
    pub async fn request(
        &self,
        ctx: &Context,
        processes: &Processes,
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
        let running = self.running(ctx, processes).await?;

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
        let (Some(running), Ok(number)) = (self.current(), params.stream_id.parse()) else {
            return;
        };
        let request = RequestId(number);
        lock(&running.active).remove(&request);
        running.queue.cancel(request);
    }

    fn current(&self) -> Option<Arc<Running>> {
        lock(&self.running)
            .as_ref()
            .map(|(_, running)| running.clone())
    }

    /// Drops every stream, when the folder they belong to is replaced.
    pub fn cancel_all(&self) {
        if let Some(running) = self.current() {
            for request in lock(&running.active).drain() {
                running.queue.cancel(request);
            }
        }
    }
}

/// The folder for one project's thumbnails: `<host cache>/<project key>`, so every project's
/// cache sits under the sprout's own storage and Croft's uninstall clears them all, and never
/// inside the project (BL-1). The key is Croft's project id, which Croft makes from a hash of the
/// project's path, so it is the same on every open. The host's cache (`storage.cachePath`,
/// served since Croft 0.5 to a sidecar with no manifest permission, and trimmed oldest-first
/// under Croft's cap) is asked for each time a project's queue starts.
///
/// Only a host that doesn't serve it (`MethodNotFound`, an older Croft) gets the folder the
/// thumbnails had before it did: under the system's temporary folder, outside the project, and
/// readable as before. Any other refusal is the caller's error, as it always was.
async fn cache_folder(ctx: &Context, project: &str) -> Result<PathBuf, RpcError> {
    let answer: Value = match ctx.client.call("storage.cachePath", &json!({})).await {
        Ok(answer) => answer,
        Err(refused) if refused.code == ErrorCode::MethodNotFound => {
            return Ok(std::env::temp_dir()
                .join("bloom-preview-cache")
                .join("thumbs"));
        }
        Err(refused) => return Err(refused),
    };
    let path = answer["path"]
        .as_str()
        .ok_or_else(|| error(ErrorCode::InternalError, "The host gave no cache folder."))?;
    Ok(project_folder(Path::new(path), project))
}

/// A project id as one safe folder name; Croft's are hex already.
pub fn project_folder(cache: &Path, project: &str) -> PathBuf {
    let key: String = project
        .chars()
        .take(64)
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let key = if key.is_empty() { "_".to_owned() } else { key };
    cache.join(key)
}

/// The picture of an audio file (FR-18): its cover art, and when it has none or it won't decode,
/// a waveform drawn from the decoded peaks. No FFmpeg, or nothing to draw, is a failed thumbnail:
/// the tile keeps its placeholder.
async fn audio_picture(
    ctx: &Context,
    processes: &Processes,
    path: &Path,
    edge: u32,
) -> Result<Vec<u8>, ThumbError> {
    let cover = processes
        .run(ctx, "ffmpeg", &audio::cover_args(path), AUDIO_WITHIN)
        .await;
    if let Ok(done) = cover
        && done.code == Some(0)
        && !done.stdout.is_empty()
        && let Ok(webp) = thumbs::from_picture(&done.stdout, edge)
    {
        return Ok(webp);
    }
    let decoded = processes
        .run(ctx, "ffmpeg", &audio::peaks_args(path), AUDIO_WITHIN)
        .await
        .map_err(|_| ThumbError::Io {
            message: "FFmpeg can't be run".to_owned(),
        })?;
    let peaks = audio::peaks(&decoded.stdout, edge as usize);
    thumbs::waveform(&peaks, edge)
}

/// A frame of a video (FR-4): FFmpeg's picture a second in, or the first one for a clip shorter
/// than that. No FFmpeg, or a file it can't read, is a failed thumbnail: the tile keeps its
/// placeholder, and the view asks again when it is shown again.
async fn video_frame(
    ctx: &Context,
    processes: &Processes,
    gate: &tokio::sync::Semaphore,
    path: &Path,
    edge: u32,
) -> Result<Vec<u8>, ThumbError> {
    // The gate is never closed.
    let _turn = gate.acquire().await.map_err(|_| ThumbError::Io {
        message: "the frame queue is closed".to_owned(),
    })?;
    for at in [video::FRAME_AT, video::FIRST] {
        let run = processes
            .run(
                ctx,
                "ffmpeg",
                &video::frame_args(path, at, edge),
                VIDEO_WITHIN,
            )
            .await;
        match run {
            Ok(done) if done.code == Some(0) && !done.stdout.is_empty() => {
                if let Ok(webp) = thumbs::from_picture(&done.stdout, edge) {
                    return Ok(webp);
                }
            }
            // Past the end prints nothing; the first frame is tried next.
            Ok(_) | Err(Failed::TooSlow) => {}
            Err(_) => {
                return Err(ThumbError::Io {
                    message: "FFmpeg can't be run".to_owned(),
                });
            }
        }
    }
    Err(ThumbError::decode("FFmpeg printed no frame"))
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
