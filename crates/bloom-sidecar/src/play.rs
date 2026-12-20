// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `bloom.play`: probes a video or audio file with `ffprobe` and picks how it reaches the
//! viewer (FR-16, BL-5). The direct plan answers with the host's streaming URL; remux and
//! transcode name the plan and the stream's type, and the stream itself follows in M2-3.
//!
//! `ffprobe` is found on `PATH` only, by the host (Q1 of the M2 plan is open with Croft). Without
//! it a file the webview's own player is likely to take is still tried directly, as before.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use bloom_core::index::Item;
use bloom_core::play::{self, Caps, Decision, Plan, Probe};
use croft_protocol::{ErrorCode, RpcError};
use serde::{Deserialize, Serialize};
use srctool_sprout::Context;

use crate::gallery::error;
use crate::media;
use crate::process::{Failed, Processes};

/// `ffprobe` reads a header; a file that takes longer than this is on a drive that isn't there.
const PROBE_WITHIN: Duration = Duration::from_secs(20);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayParams {
    pub id: String,
    pub caps: CapsParams,
    // Later tasks start at a time and pick tracks; a direct plan needs none of them.
    #[serde(default)]
    #[allow(dead_code)]
    at: Option<f64>,
    #[serde(default, rename = "audioTrack")]
    #[allow(dead_code)]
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

#[derive(Default)]
pub struct Player {
    next: AtomicU64,
}

impl Player {
    pub async fn play(
        &self,
        processes: &Processes,
        ctx: &Context,
        item: Item,
        project_path: String,
        params: PlayParams,
    ) -> Result<PlayResult, RpcError> {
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
        let url = match decision.plan {
            Plan::Direct => Some(
                media::url(ctx, &project_path)
                    .await?
                    .ok_or_else(|| {
                        error(
                            ErrorCode::NotAvailable,
                            "The host has no streaming address.",
                        )
                    })?
                    .into_url(),
            ),
            // The stream is M2-3's.
            Plan::Remux | Plan::Transcode => None,
        };
        Ok(PlayResult {
            play_id: format!("p{}", self.next.fetch_add(1, Ordering::Relaxed) + 1),
            plan: decision.plan.as_str(),
            url,
            mime: decision.mime,
            duration_ms: probe.as_ref().and_then(|probe| probe.duration_ms),
            tracks: probe.as_ref().map(Tracks::of).unwrap_or_default(),
        })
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
