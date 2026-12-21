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
use bloom_core::play::subtitles;
use bloom_core::play::transcode::{self as convert, Encoder, Os, Quality, Transcode};
use bloom_core::play::{self, Caps, Choice, Decision, Plan, Probe, Remux, VideoStream};
use croft_protocol::{ErrorCode, RpcError};
use serde::{Deserialize, Serialize};
use srctool_sprout::Context;
use tokio::sync::Mutex as Async;

use crate::gallery::error;
use crate::media;
use crate::process::{Failed, Processes};
use crate::remux::{self, Running, Watch, coded};
use crate::transcode::{self, Detected};

/// `ffprobe` reads a header; a file that takes longer than this is on a drive that isn't there.
const PROBE_WITHIN: Duration = Duration::from_secs(20);
/// A text track is read in one pass over the file, which is longer than a header.
const SUBTITLES_WITHIN: Duration = Duration::from_secs(120);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayParams {
    pub id: String,
    pub caps: CapsParams,
    #[serde(default)]
    at: Option<f64>,
    /// The `id` of an audio track (FR-19); the file's default when absent.
    #[serde(default, rename = "audioTrack")]
    audio_track: Option<u32>,
    /// The `id` of a subtitle track; only a picture one changes what FFmpeg makes (it is drawn
    /// into the video), a text one is fetched with `bloom.subtitles`.
    #[serde(default)]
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

/// `bloom.play.tracks`: another audio track, or a picture subtitle, for a play that has a stream.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TracksParams {
    #[serde(rename = "playId")]
    play_id: String,
    #[serde(default, rename = "audioTrack")]
    audio_track: Option<u32>,
    #[serde(default)]
    subtitle: Option<u32>,
}

/// `bloom.play.tracks` answers with no stream: FFmpeg has stopped, and the player asks for the
/// next one with `bloom.play.seek` from where it is, which starts it with the new tracks.
#[derive(Serialize)]
pub struct TracksResult {
    #[serde(rename = "streamId", skip_serializing_if = "Option::is_none")]
    stream_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubtitlesParams {
    pub id: String,
    pub track: u32,
}

#[derive(Serialize)]
pub struct SubtitlesResult {
    vtt: String,
}

#[derive(Serialize)]
pub struct SeekResult {
    #[serde(rename = "streamId")]
    stream_id: String,
}

/// What FFmpeg is asked to make of a play's file.
enum Mode {
    /// `-c copy` of the main video and audio.
    Remux { video: u32, audio: Option<u32> },
    /// H.264 and AAC; an audio file has no `video` and needs no encoder.
    Transcode {
        video: Option<u32>,
        audio: Option<u32>,
        encoder: Encoder,
        source_height: Option<u32>,
        /// Tone-map it: the picture is HDR and this FFmpeg can.
        hdr: bool,
        /// Shared with the run that watches the speed, which steps it down.
        quality: Arc<Mutex<Quality>>,
        /// A picture subtitle (PGS, VobSub) drawn into the video (FR-19).
        burn: Option<u32>,
    },
}

impl Mode {
    /// The audio stream FFmpeg maps.
    fn audio(&self) -> Option<u32> {
        match self {
            Self::Remux { audio, .. } | Self::Transcode { audio, .. } => *audio,
        }
    }

    fn set_audio(&mut self, track: u32) {
        match self {
            Self::Remux { audio, .. } | Self::Transcode { audio, .. } => *audio = Some(track),
        }
    }
}

/// A play that has a stream: what is needed to start its FFmpeg again.
struct Live {
    path: PathBuf,
    mode: Mode,
    /// What the file has, to check the tracks a switch asks for.
    probe: Probe,
    running: Option<Running>,
}

impl Live {
    /// Opens a stream and starts FFmpeg at `start` seconds.
    async fn start(
        &self,
        ctx: &Context,
        processes: &Processes,
        play_id: &str,
        start: Option<f64>,
    ) -> Result<Running, RpcError> {
        match &self.mode {
            Mode::Remux { video, audio } => {
                remux::start(
                    ctx,
                    processes,
                    play_id,
                    &Remux {
                        path: &self.path,
                        start,
                        video: *video,
                        audio: *audio,
                    },
                )
                .await
            }
            Mode::Transcode {
                video,
                audio,
                encoder,
                source_height,
                hdr,
                quality,
                burn,
            } => {
                let now = *quality
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let args = convert::transcode_args(&Transcode {
                    path: &self.path,
                    start,
                    video: *video,
                    audio: *audio,
                    encoder: *encoder,
                    quality: now,
                    source_height: *source_height,
                    hdr: *hdr,
                    burn: *burn,
                });
                // Only a picture is watched: sound is never too slow.
                let watch = video.is_some().then(|| Watch {
                    quality: quality.clone(),
                    source_height: *source_height,
                });
                remux::start_with(ctx, processes, play_id, args, watch).await
            }
        }
    }
}

#[derive(Default)]
pub struct Player {
    next: AtomicU64,
    /// Plays with a stream; one at a time per play, so a seek can't overlap another.
    plays: Mutex<HashMap<String, Arc<Async<Live>>>>,
    /// The encoder, asked for once.
    detected: tokio::sync::OnceCell<Detected>,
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
        let choice = Choice {
            audio: params.audio_track,
            subtitle: params.subtitle,
        };
        let caps = Caps {
            mime: params.caps.mime,
            mse: params.caps.mse,
        };
        let (decision, probe) = match probe(processes, ctx, &item.path).await? {
            Some(probe) => {
                let decision = play::plan_with(&probe, &caps, &choice).map_err(|why| {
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
            Plan::Remux | Plan::Transcode => {
                let probe = probe.as_ref().ok_or_else(|| {
                    error(
                        ErrorCode::InternalError,
                        "A conversion needs the file's streams.",
                    )
                })?;
                // The chosen track if the file has it, else the file's own.
                let audio = choice
                    .audio
                    .filter(|track| probe.audio.iter().any(|audio| audio.index == *track))
                    .or_else(|| probe.main_audio().map(|audio| audio.index));
                let video = probe.main_video();
                let mode = if decision.plan == Plan::Remux {
                    let video = video.map(|video| video.index).ok_or_else(|| {
                        error(ErrorCode::InternalError, "A remux needs a video stream.")
                    })?;
                    Mode::Remux { video, audio }
                } else {
                    self.transcode_mode(processes, ctx, video, audio, probe.burn(&choice))
                        .await?
                };
                let live = Live {
                    path: item.path.clone(),
                    mode,
                    probe: probe.clone(),
                    running: None,
                };
                let running = live.start(ctx, processes, &play_id, at).await?;
                stream_id = Some(running.stream_id.clone());
                let live = Arc::new(Async::new(Live {
                    running: Some(running),
                    ..live
                }));
                self.plays().insert(play_id.clone(), live);
            }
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

    /// The encoder and quality of a conversion; an audio file has none.
    async fn transcode_mode(
        &self,
        processes: &Processes,
        ctx: &Context,
        video: Option<&VideoStream>,
        audio: Option<u32>,
        burn: Option<u32>,
    ) -> Result<Mode, RpcError> {
        let Some(video) = video else {
            return Ok(Mode::Transcode {
                video: None,
                audio,
                encoder: Encoder::X264,
                source_height: None,
                hdr: false,
                quality: Arc::new(Mutex::new(Quality::Source)),
                burn: None,
            });
        };
        let detected = self
            .detected
            .get_or_try_init(|| transcode::detect(ctx, processes, Os::current()))
            .await?;
        let encoder = detected.encoder.ok_or_else(|| {
            coded(
                -32014,
                "bloom-ffmpeg-failed",
                "This FFmpeg has no H.264 encoder.",
            )
        })?;
        Ok(Mode::Transcode {
            video: Some(video.index),
            audio,
            encoder,
            source_height: video.height,
            hdr: video.hdr && detected.tonemaps,
            quality: Arc::new(Mutex::new(Quality::first(video.height))),
            burn,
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
        let running = live
            .start(ctx, processes, &params.play_id, Some(at))
            .await?;
        let stream_id = running.stream_id.clone();
        live.running = Some(running);
        Ok(SeekResult { stream_id })
    }

    /// `bloom.play.tracks`: sets the tracks FFmpeg maps and stops the running one, so the next
    /// stream (the player's `bloom.play.seek`) has them. A track the file doesn't have, a picture
    /// subtitle for a play that can't draw it (a remux copies, it doesn't draw) and a play that
    /// is direct are refused: the viewer asks `bloom.play` again with the choice for those.
    pub async fn tracks(
        &self,
        processes: &Processes,
        ctx: &Context,
        params: TracksParams,
    ) -> Result<TracksResult, RpcError> {
        let live = self.live(&params.play_id)?;
        let mut live = live.lock().await;
        let mut changed = false;
        if let Some(track) = params.audio_track {
            if !live.probe.audio.iter().any(|audio| audio.index == track) {
                return Err(error(
                    ErrorCode::InvalidParams,
                    "The file has no such audio track.",
                ));
            }
            if live.mode.audio() != Some(track) {
                live.mode.set_audio(track);
                changed = true;
            }
        }
        if let Some(track) = params.subtitle {
            let Some(found) = live.probe.subtitles.iter().find(|s| s.index == track) else {
                return Err(error(
                    ErrorCode::InvalidParams,
                    "The file has no such subtitle track.",
                ));
            };
            let image = found.image;
            if let Mode::Transcode { burn, .. } = &mut live.mode {
                // A picture is drawn in; a text track is the viewer's, so it ends any drawn one.
                let wanted = image.then_some(track);
                if *burn != wanted {
                    *burn = wanted;
                    changed = true;
                }
            } else if image {
                return Err(unsupported(
                    "A picture subtitle needs the video converted: ask to play it again with the subtitle.",
                ));
            }
        }
        if changed && let Some(running) = live.running.take() {
            running.stop(ctx, processes).await;
        }
        Ok(TracksResult { stream_id: None })
    }

    /// `bloom.subtitles`: a text track as WebVTT, read out of the file by FFmpeg.
    pub async fn subtitles(
        &self,
        processes: &Processes,
        ctx: &Context,
        item: Item,
        params: SubtitlesParams,
    ) -> Result<SubtitlesResult, RpcError> {
        let Some(probe) = probe(processes, ctx, &item.path).await? else {
            return Err(remux::missing());
        };
        let track = probe
            .subtitles
            .iter()
            .find(|subtitle| subtitle.index == params.track)
            .ok_or_else(|| {
                error(
                    ErrorCode::InvalidParams,
                    "The file has no such subtitle track.",
                )
            })?;
        let source = subtitles::source_of(&track.codec).ok_or_else(|| {
            error(
                ErrorCode::InvalidParams,
                "This subtitle track is a picture, which is drawn into the video, not shown as text.",
            )
        })?;
        let args = subtitles::extract_args(&item.path, params.track, source);
        let output = match processes.run(ctx, "ffmpeg", &args, SUBTITLES_WITHIN).await {
            Ok(output) => output,
            Err(Failed::Missing) => return Err(remux::missing()),
            Err(Failed::TooSlow) => {
                return Err(unsupported("Reading the subtitles took too long."));
            }
            Err(Failed::Host(refused)) => return Err(refused),
        };
        if output.code != Some(0) {
            let tail = output.stderr.lines().last().unwrap_or("no reason given");
            return Err(unsupported(format!(
                "FFmpeg can't read the subtitles: {tail}"
            )));
        }
        let text = String::from_utf8_lossy(&output.stdout);
        Ok(SubtitlesResult {
            vtt: subtitles::to_vtt(source, &text),
        })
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
pub(crate) async fn probe(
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
