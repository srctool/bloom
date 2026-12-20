// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `bloom.play`: probes a video or audio file with `ffprobe` and picks how it reaches the
//! viewer (FR-16, BL-5). The direct plan answers with the host's streaming URL; remux and
//! transcode name the plan and the stream's type, and the stream itself follows in M2-3.
//!
//! `ffprobe` is found on `PATH` only, by the host (Q1 of the M2 plan is open with Croft). Without
//! it a file the webview's own player is likely to take is still tried directly, as before.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bloom_core::index::Item;
use bloom_core::play::{self, Caps, Decision, Plan, Probe, Remux};
use croft_protocol::{ErrorCode, RpcError};
use serde::{Deserialize, Serialize};
use srctool_sprout::Context;
use tokio::sync::Mutex as Async;

use crate::gallery::error;
use crate::media;
use crate::process::{Failed, Processes};
use crate::remux::{self, Running};

/// `ffprobe` reads a header; a file that takes longer than this is on a drive that isn't there.
const PROBE_WITHIN: Duration = Duration::from_secs(20);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayParams {
    pub id: String,
    pub caps: CapsParams,
    // Track and subtitle choice is M2-7's; a remux copies the file's main video and audio.
    #[serde(default)]
    at: Option<f64>,
    #[serde(default, rename = "audioTrack")]
    audio_track: Option<u32>,
    #[serde(default)]
    #[allow(dead_code)]
    subtitle: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapsParams {
    #[serde(default)]
    mime: Vec<String>,
    #[serde(default)]
    mse: Vec<String>,
}

#[derive(Serialize)]
pub struct PlayResult {
    #[serde(rename = "playId")]
    play_id: String,
    plan: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    /// The stream a remux is written to.
    #[serde(rename = "streamId", skip_serializing_if = "Option::is_none")]
    stream_id: Option<String>,
    mime: String,
    #[serde(rename = "durationMs", skip_serializing_if = "Option::is_none")]
    duration_ms: Option<u64>,
    tracks: Tracks,
}

#[derive(Serialize, Default)]
struct Tracks {
    audio: Vec<AudioTrack>,
    subtitles: Vec<SubtitleTrack>,
}

#[derive(Serialize)]
struct AudioTrack {
    id: u32,
    codec: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    channels: Option<u32>,
    default: bool,
}

#[derive(Serialize)]
struct SubtitleTrack {
    id: u32,
    codec: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    /// A picture (PGS, VobSub): burned in, not shown as text.
    image: bool,
}

impl Tracks {
    fn of(probe: &Probe) -> Self {
        Self {
            audio: probe
                .audio
                .iter()
                .map(|audio| AudioTrack {
                    id: audio.index,
                    codec: audio.codec.clone(),
                    language: audio.language.clone(),
                    title: audio.title.clone(),
                    channels: audio.channels,
                    default: probe
                        .main_audio()
                        .is_some_and(|main| main.index == audio.index),
                })
                .collect(),
            subtitles: probe
                .subtitles
                .iter()
                .map(|subtitle| SubtitleTrack {
                    id: subtitle.index,
                    codec: subtitle.codec.clone(),
                    language: subtitle.language.clone(),
                    title: subtitle.title.clone(),
                    image: subtitle.image,
                })
                .collect(),
        }
    }
}

/// `bloom-video-play-unsupported` (-32011): no plan works.
fn unsupported(why: impl Into<String>) -> RpcError {
    let mut refused = RpcError::with_message(
        ErrorCode::sprout(-32011).unwrap_or(ErrorCode::NotAvailable),
        why,
    );
    refused = refused.with_data_code("bloom-video-play-unsupported", None);
    refused
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeekParams {
    #[serde(rename = "playId")]
    play_id: String,
    at: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StopParams {
    #[serde(rename = "playId")]
    play_id: String,
}

#[derive(Serialize)]
pub struct SeekResult {
    #[serde(rename = "streamId")]
    stream_id: String,
}

/// A play that has a stream: what is needed to start its FFmpeg again.
struct Live {
    path: PathBuf,
    video: u32,
    audio: Option<u32>,
    running: Option<Running>,
}

#[derive(Default)]
pub struct Player {
    next: AtomicU64,
    /// Only remux plays; one at a time per play, so a seek can't overlap another.
    plays: Mutex<HashMap<String, Arc<Async<Live>>>>,
}

/// A start the viewer may ask for: finite and not beyond a week.
fn start_time(at: f64) -> Result<f64, RpcError> {
    if at.is_finite() && (0.0..=play::MAX_START_SECONDS).contains(&at) {
        Ok(at)
    } else {
        Err(error(
            ErrorCode::InvalidParams,
            "`at` is not a time in the file.",
        ))
    }
}

impl Player {
    fn plays(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Async<Live>>>> {
        self.plays
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Stops every FFmpeg: another file was asked for, or the window was hidden.
    pub async fn stop_all(&self, ctx: &Context, processes: &Processes) {
        let all: Vec<_> = self.plays().drain().map(|(_, live)| live).collect();
        for live in all {
            if let Some(running) = live.lock().await.running.take() {
                running.stop(ctx, processes).await;
            }
        }
    }

    pub async fn play(
        &self,
        processes: &Processes,
        ctx: &Context,
        item: Item,
        project_path: String,
        params: PlayParams,
    ) -> Result<PlayResult, RpcError> {
        let at = params.at.map(start_time).transpose()?;
        let audio_track = params.audio_track;
        let caps = Caps {
            mime: params.caps.mime,
            mse: params.caps.mse,
        };
        let (decision, probe) = match probe(processes, ctx, &item.path).await? {
            Some(probe) => {
                let decision = play::plan(&probe, &caps).map_err(|why| {
                    unsupported(format!("Bloom can't play {}: {why}.", item.name))
                })?;
                (decision, Some(probe))
            }
            None => (unprobed(&item, &caps)?, None),
        };
        // One file at a time is on screen.
        self.stop_all(ctx, processes).await;
        let play_id = format!("p{}", self.next.fetch_add(1, Ordering::Relaxed) + 1);
        let mut url = None;
        let mut stream_id = None;
        match decision.plan {
            Plan::Direct => {
                url = Some(
                    media::url(ctx, &project_path)
                        .await?
                        .ok_or_else(|| {
                            error(
                                ErrorCode::NotAvailable,
                                "The host has no streaming address.",
                            )
                        })?
                        .into_url(),
                );
            }
            Plan::Remux => {
                let probe = probe.as_ref().ok_or_else(|| {
                    error(
                        ErrorCode::InternalError,
                        "A remux needs the file's streams.",
                    )
                })?;
                let video = probe.main_video().map(|video| video.index).ok_or_else(|| {
                    error(ErrorCode::InternalError, "A remux needs a video stream.")
                })?;
                let audio = audio_track.or_else(|| probe.main_audio().map(|audio| audio.index));
                let mut live = Live {
                    path: item.path.clone(),
                    video,
                    audio,
                    running: None,
                };
                let running = remux::start(
                    ctx,
                    processes,
                    &play_id,
                    &Remux {
                        path: &live.path,
                        start: at,
                        video,
                        audio,
                    },
                )
                .await?;
                stream_id = Some(running.stream_id.clone());
                live.running = Some(running);
                self.plays()
                    .insert(play_id.clone(), Arc::new(Async::new(live)));
            }
            // The conversion is M2-4's.
            Plan::Transcode => {}
        }
        Ok(PlayResult {
            play_id,
            plan: decision.plan.as_str(),
            url,
            stream_id,
            mime: decision.mime,
            duration_ms: probe.as_ref().and_then(|probe| probe.duration_ms),
            tracks: probe.as_ref().map(Tracks::of).unwrap_or_default(),
        })
    }

    fn live(&self, play_id: &str) -> Result<Arc<Async<Live>>, RpcError> {
        self.plays()
            .get(play_id)
            .cloned()
            .ok_or_else(|| error(ErrorCode::NotFound, "There's no such play."))
    }

    /// `bloom.play.seek`: the old FFmpeg ends before the new one starts.
    pub async fn seek(
        &self,
        processes: &Processes,
        ctx: &Context,
        params: SeekParams,
    ) -> Result<SeekResult, RpcError> {
        let at = start_time(params.at)?;
        let live = self.live(&params.play_id)?;
        let mut live = live.lock().await;
        if let Some(running) = live.running.take() {
            running.stop(ctx, processes).await;
        }
        let running = remux::start(
            ctx,
            processes,
            &params.play_id,
            &Remux {
                path: &live.path,
                start: Some(at),
                video: live.video,
                audio: live.audio,
            },
        )
        .await?;
        let stream_id = running.stream_id.clone();
        live.running = Some(running);
        Ok(SeekResult { stream_id })
    }

    /// `bloom.play.stop`.
    pub async fn stop(
        &self,
        processes: &Processes,
        ctx: &Context,
        params: StopParams,
    ) -> Result<(), RpcError> {
        let Some(live) = self.plays().remove(&params.play_id) else {
            return Err(error(ErrorCode::NotFound, "There's no such play."));
        };
        if let Some(running) = live.lock().await.running.take() {
            running.stop(ctx, processes).await;
        }
        Ok(())
    }
}

/// With no `ffprobe`: the plan for a file by its name, or why there is none.
fn unprobed(item: &Item, caps: &Caps) -> Result<Decision, RpcError> {
    let extension = item
        .path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let is_video = item.kind == bloom_core::walk::MediaKind::Video;
    play::plan_unprobed(&extension, is_video, caps).ok_or_else(|| {
        unsupported(format!(
            "Bloom can't play {} without FFmpeg. Get FFmpeg, or open the file in its default app.",
            item.name
        ))
    })
}

/// What `ffprobe` says of the file; `None` when there is no `ffprobe` to ask.
async fn probe(
    processes: &Processes,
    ctx: &Context,
    path: &Path,
) -> Result<Option<Probe>, RpcError> {
    let args = play::probe_args(path);
    let output = match processes.run(ctx, "ffprobe", &args, PROBE_WITHIN).await {
        Ok(output) => output,
        Err(Failed::Missing) => return Ok(None),
        Err(Failed::TooSlow) => {
            return Err(unsupported("The file took too long to read."));
        }
        Err(Failed::Host(refused)) => return Err(refused),
    };
    if output.code != Some(0) {
        let tail = output.stderr.lines().last().unwrap_or("no reason given");
        return Err(unsupported(format!("FFmpeg can't read the file: {tail}")));
    }
    let json = String::from_utf8_lossy(&output.stdout);
    play::parse(&json)
        .map(Some)
        .map_err(|failed| unsupported(format!("FFmpeg's answer can't be used: {failed}")))
}
