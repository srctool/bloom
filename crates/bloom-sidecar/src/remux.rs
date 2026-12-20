// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! One FFmpeg per play: `-c copy` into fragmented MP4 on stdout, which is written to a host
//! stream the viewer pulls (FR-16, BL-5). A seek, a stop, another file or the window being hidden
//! kills it; a seek then starts the next one, so two never run for one play.
//!
//! The host passes a program's output on as `process.output` notifications and can't slow the
//! program down, so what the viewer hasn't pulled yet waits here. It is capped at
//! [`QUEUE_CAP`]; past that the play fails and says so (Q2 of the M2 plan: a stdout-to-stream
//! pipe in Croft would remove the cap).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bloom_core::play::transcode::{Monitor, Quality, parse_progress};
use bloom_core::play::{self, Remux};
use croft_protocol::{ErrorCode, RpcError};
use serde_json::{Value, json};
use srctool_sprout::Context;
use tokio::task::JoinHandle;

use crate::gallery::{error, publish};
use crate::process::{Event, Failed, Processes};

/// `bloom.play.state` is published under this topic.
pub const STATE_TOPIC: &str = "srctool.bloom.play.state";
/// What may wait for the viewer before the play is given up.
const QUEUE_CAP: usize = 256 * 1024 * 1024;
/// One `streams.write`: a small base64 chunk keeps the host's 1 MiB buffer moving.
const CHUNK: usize = 256 * 1024;
/// How many error lines of FFmpeg go into the message.
const ERROR_LINES: usize = 6;

/// What a running FFmpeg is: stop it with [`Running::stop`].
pub struct Running {
    pub stream_id: String,
    process_id: String,
    cancelled: Arc<AtomicBool>,
    task: JoinHandle<()>,
}

/// A transcode that steps down the quality ladder when FFmpeg can't keep up (NFR-8).
pub struct Watch {
    /// The quality FFmpeg runs at now; the play keeps it, so a seek starts at the same one.
    pub quality: Arc<Mutex<Quality>>,
    pub source_height: Option<u32>,
}

/// `bloom-ffmpeg-missing` (-32013).
pub fn missing() -> RpcError {
    coded(
        -32013,
        "bloom-ffmpeg-missing",
        "FFmpeg isn't on this device. Get FFmpeg to play this file.",
    )
}

pub fn coded(number: i64, code: &str, message: impl Into<String>) -> RpcError {
    RpcError::with_message(
        ErrorCode::sprout(number).unwrap_or(ErrorCode::NotAvailable),
        message,
    )
    .with_data_code(code, None)
}

/// What `quality` says in a state: only a transcode has one.
fn current(watch: Option<&Watch>) -> Option<Quality> {
    watch.map(|watch| {
        *watch
            .quality
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    })
}

async fn state(
    ctx: &Context,
    play_id: &str,
    watch: Option<&Watch>,
    state: &str,
    failed: Option<(&str, String)>,
) {
    let mut payload = json!({ "playId": play_id, "state": state });
    if let Some(quality) = current(watch) {
        payload["quality"] = json!(quality.as_str());
    }
    if let Some((code, message)) = failed {
        payload["error"] = json!({ "code": code, "message": message });
    }
    publish(ctx, STATE_TOPIC, payload).await;
}

/// Opens a stream and starts FFmpeg copying `path` from `start` seconds into it.
pub async fn start(
    ctx: &Context,
    processes: &Processes,
    play_id: &str,
    remux: &Remux<'_>,
) -> Result<Running, RpcError> {
    start_with(ctx, processes, play_id, play::remux_args(remux), None).await
}

/// Opens a stream and starts FFmpeg with `args`, which print fragmented MP4 on stdout. With a
/// `watch` its `-progress` is read and the quality steps down when it falls behind.
pub async fn start_with(
    ctx: &Context,
    processes: &Processes,
    play_id: &str,
    args: Vec<String>,
    watch: Option<Watch>,
) -> Result<Running, RpcError> {
    let opened: Value = ctx
        .client
        .call("streams.open", &json!({ "kind": "video" }))
        .await?;
    let stream_id = opened["streamId"]
        .as_str()
        .ok_or_else(|| error(ErrorCode::InternalError, "The host gave no stream."))?
        .to_owned();
    let streaming = match processes.stream(ctx, "ffmpeg", &args).await {
        Ok(streaming) => streaming,
        Err(failure) => {
            close(ctx, &stream_id).await;
            return Err(match failure {
                Failed::Missing => missing(),
                Failed::TooSlow => error(ErrorCode::InternalError, "FFmpeg didn't start."),
                Failed::Host(refused) => refused,
            });
        }
    };
    state(ctx, play_id, watch.as_ref(), "starting", None).await;
    let process_id = streaming.id.clone();
    let cancelled = Arc::new(AtomicBool::new(false));
    let task = tokio::spawn(pump(
        ctx.clone(),
        processes.clone(),
        play_id.to_owned(),
        stream_id.clone(),
        streaming,
        cancelled.clone(),
        watch,
    ));
    Ok(Running {
        stream_id,
        process_id,
        cancelled,
        task,
    })
}

async fn close(ctx: &Context, stream_id: &str) {
    let _: Result<Value, RpcError> = ctx
        .client
        .call("streams.close", &json!({ "streamId": stream_id }))
        .await;
}

/// The last lines FFmpeg said, for a message under **Details**.
fn last_lines(stderr: &str) -> String {
    let lines: Vec<&str> = stderr.lines().filter(|l| !l.trim().is_empty()).collect();
    let from = lines.len().saturating_sub(ERROR_LINES);
    lines[from..].join("\n")
}

/// What the pump reads of stderr: whole lines, the progress blocks of a transcode told from
/// the error messages.
struct Stderr {
    partial: String,
    monitor: Monitor,
    /// The last lines that weren't progress: what FFmpeg said was wrong.
    said: VecDeque<String>,
}

impl Stderr {
    /// Takes a piece of stderr; true when the transcode has been too slow for long enough.
    fn feed(&mut self, bytes: &[u8], watching: bool) -> bool {
        self.partial.push_str(&String::from_utf8_lossy(bytes));
        let mut slow = false;
        while let Some(end) = self.partial.find('\n') {
            let line: String = self.partial.drain(..=end).collect();
            let line = line.trim_end();
            if line.trim().is_empty() {
                continue;
            }
            match watching.then(|| parse_progress(line)).flatten() {
                Some(progress) => slow |= self.monitor.feed(progress),
                None => {
                    if self.said.len() == ERROR_LINES {
                        self.said.pop_front();
                    }
                    self.said.push_back(line.to_owned());
                }
            }
        }
        slow
    }
}

/// Stops a transcode that can't keep up: one step down the ladder, which the viewer is told
/// of and answers with a seek to where it is (it starts the next FFmpeg at the lower quality),
/// or, at the bottom, the play fails with `bloom-transcode-too-slow`.
async fn too_slow(
    ctx: &Context,
    processes: &Processes,
    play_id: &str,
    stream_id: &str,
    process_id: &str,
    watch: &Watch,
) {
    let lower = {
        let mut quality = watch
            .quality
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let lower = quality.lower(watch.source_height);
        if let Some(lower) = lower {
            *quality = lower;
        }
        lower
    };
    if lower.is_some() {
        // `starting` after `playing` is the step down; the stream ends when the viewer has been told.
        state(ctx, play_id, Some(watch), "starting", None).await;
    } else {
        let message = "This computer can't convert the video fast enough, even at 720p.";
        let failed = Some(("bloom-transcode-too-slow", message.to_owned()));
        state(ctx, play_id, Some(watch), "failed", failed).await;
    }
    processes.kill(ctx, process_id).await;
    close(ctx, stream_id).await;
}

async fn pump(
    ctx: Context,
    processes: Processes,
    play_id: String,
    stream_id: String,
    mut streaming: crate::process::Streaming,
    cancelled: Arc<AtomicBool>,
    watch: Option<Watch>,
) {
    let mut first = true;
    let mut errors = Stderr {
        partial: String::new(),
        monitor: Monitor::default(),
        said: VecDeque::new(),
    };
    while let Some(event) = streaming.events.recv().await {
        if cancelled.load(Ordering::SeqCst) {
            return;
        }
        match event {
            Event::Out(bytes) => {
                let queued = streaming.pending.load(Ordering::SeqCst);
                if queued > QUEUE_CAP {
                    processes.kill(&ctx, &streaming.id).await;
                    close(&ctx, &stream_id).await;
                    let message = "The player isn't reading as fast as the video is copied.";
                    let failed = Some(("bloom-ffmpeg-failed", message.to_owned()));
                    state(&ctx, &play_id, watch.as_ref(), "failed", failed).await;
                    return;
                }
                for part in bytes.chunks(CHUNK) {
                    if !write(&ctx, &stream_id, part, &cancelled).await {
                        // The viewer's side is gone (stream closed or the call failed).
                        processes.kill(&ctx, &streaming.id).await;
                        return;
                    }
                    streaming.pending.fetch_sub(part.len(), Ordering::SeqCst);
                }
                if first {
                    first = false;
                    state(&ctx, &play_id, watch.as_ref(), "playing", None).await;
                }
            }
            Event::Err(bytes) => {
                if errors.feed(&bytes, watch.is_some())
                    && let Some(watch) = &watch
                {
                    too_slow(&ctx, &processes, &play_id, &stream_id, &streaming.id, watch).await;
                    return;
                }
            }
            Event::Exit => {
                let output = processes.finish(&streaming.id);
                close(&ctx, &stream_id).await;
                if output.code == Some(0) {
                    state(&ctx, &play_id, watch.as_ref(), "ended", None).await;
                } else {
                    // A transcode's stderr is mostly progress; the lines that weren't are the
                    // reason.
                    let said = if watch.is_some() {
                        errors.said.iter().cloned().collect::<Vec<_>>().join("\n")
                    } else {
                        last_lines(&output.stderr)
                    };
                    let message = if said.is_empty() {
                        "FFmpeg stopped without saying why.".to_owned()
                    } else {
                        said
                    };
                    let failed = Some(("bloom-ffmpeg-failed", message));
                    state(&ctx, &play_id, watch.as_ref(), "failed", failed).await;
                }
                return;
            }
        }
    }
}

/// Writes one chunk. The host's write waits while its buffer is full and gives up after a
/// while when nobody reads (a paused video); that is not an error, so it is asked again until the
/// play is stopped. `false` when the stream can't take more.
async fn write(ctx: &Context, stream_id: &str, bytes: &[u8], cancelled: &AtomicBool) -> bool {
    let params = json!({ "streamId": stream_id, "data": STANDARD.encode(bytes) });
    loop {
        match ctx.client.call::<_, Value>("streams.write", &params).await {
            Ok(_) => return true,
            Err(refused) if refused.code == ErrorCode::NotAvailable => {
                if cancelled.load(Ordering::SeqCst) {
                    return false;
                }
            }
            Err(_) => return false,
        }
    }
}

impl Running {
    /// Kills FFmpeg and closes the stream. The host has taken the kill when this returns, so a
    /// start after it never overlaps.
    pub async fn stop(self, ctx: &Context, processes: &Processes) {
        self.cancelled.store(true, Ordering::SeqCst);
        processes.kill(ctx, &self.process_id).await;
        close(ctx, &self.stream_id).await;
        self.task.abort();
    }
}
