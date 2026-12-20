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

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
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

/// `bloom-ffmpeg-missing` (-32013).
fn missing() -> RpcError {
    coded(
        -32013,
        "bloom-ffmpeg-missing",
        "FFmpeg isn't on this device. Get FFmpeg to play this file.",
    )
}

fn coded(number: i64, code: &str, message: impl Into<String>) -> RpcError {
    RpcError::with_message(
        ErrorCode::sprout(number).unwrap_or(ErrorCode::NotAvailable),
        message,
    )
    .with_data_code(code, None)
}

async fn state(ctx: &Context, play_id: &str, state: &str, failed: Option<String>) {
    let mut payload = json!({ "playId": play_id, "state": state });
    if let Some(message) = failed {
        payload["error"] = json!({ "code": "bloom-ffmpeg-failed", "message": message });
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
    let opened: Value = ctx
        .client
        .call("streams.open", &json!({ "kind": "video" }))
        .await?;
    let stream_id = opened["streamId"]
        .as_str()
        .ok_or_else(|| error(ErrorCode::InternalError, "The host gave no stream."))?
        .to_owned();
    let args = play::remux_args(remux);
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
    state(ctx, play_id, "starting", None).await;
    let process_id = streaming.id.clone();
    let cancelled = Arc::new(AtomicBool::new(false));
    let task = tokio::spawn(pump(
        ctx.clone(),
        processes.clone(),
        play_id.to_owned(),
        stream_id.clone(),
        streaming,
        cancelled.clone(),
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

async fn pump(
    ctx: Context,
    processes: Processes,
    play_id: String,
    stream_id: String,
    mut streaming: crate::process::Streaming,
    cancelled: Arc<AtomicBool>,
) {
    let mut first = true;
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
                    state(&ctx, &play_id, "failed", Some(message.into())).await;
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
                    state(&ctx, &play_id, "playing", None).await;
                }
            }
            Event::Exit => {
                let output = processes.finish(&streaming.id);
                close(&ctx, &stream_id).await;
                if output.code == Some(0) {
                    state(&ctx, &play_id, "ended", None).await;
                } else {
                    let said = last_lines(&output.stderr);
                    let message = if said.is_empty() {
                        "FFmpeg stopped without saying why.".to_owned()
                    } else {
                        said
                    };
                    state(&ctx, &play_id, "failed", Some(message)).await;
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
