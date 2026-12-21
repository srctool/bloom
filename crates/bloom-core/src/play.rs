// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Probe and the play plan (direct, remux, transcode) against the view's capabilities (BL-5).
//!
//! Everything here is pure: `ffprobe`'s JSON in, a plan out, and the arguments for the next
//! `ffprobe` run. Running the programs is the sidecar's job (through the host's `process` API),
//! so the plan tables can be tested without FFmpeg (FR-16, M2-2).
//!
//! The view tells the sidecar what its webview can do as two lists of media types with their
//! codecs, for example `video/mp4; codecs="avc1.640028"`: `mime` are what a `<video>` or
//! `<audio>` element plays by itself (`canPlayType`), `mse` are what a `SourceBuffer` takes
//! (`MediaSource.isTypeSupported`). A stream's codec counts as supported when an entry of the
//! right container names its family (`avc1`, `mp4a.40`, …); the exact profile and level aren't
//! compared, except for H.264, where webviews play 8-bit 4:2:0 only.

use std::path::Path;

use serde_json::Value;
use thiserror::Error;

pub mod subtitles;
pub mod transcode;

/// What the view can play, as it reports them (`bloom.play`'s `caps`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Caps {
    /// Types an element plays by itself: the direct plan.
    pub mime: Vec<String>,
    /// Types a Media Source Extensions buffer takes: the remux and transcode plans.
    pub mse: Vec<String>,
}

/// How a file reaches the viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// The webview plays the container and codecs: the host's file streaming URL (BL-2).
    Direct,
    /// Codecs are supported, the container isn't: `-c copy` to fragmented MP4.
    Remux,
    /// A codec isn't supported: H.264/AAC in fragmented MP4.
    Transcode,
}

impl Plan {
    /// The word the protocol uses.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Remux => "remux",
            Self::Transcode => "transcode",
        }
    }
}

/// Why nothing can play a file.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum Unsupported {
    #[error("the file has no video or audio stream")]
    NoStreams,
    #[error("the viewer can't play H.264 and AAC from a stream, which a conversion needs")]
    NoConversionTarget,
}

/// Why `ffprobe`'s answer can't be used.
#[derive(Debug, Error)]
pub enum ProbeError {
    #[error("ffprobe's answer isn't JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("ffprobe's answer has no `format`")]
    NoFormat,
}

/// The container, as far as plans care.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Container {
    Mp4,
    /// QuickTime: the same demuxer as MP4, but a different type, which not every webview plays.
    Mov,
    Matroska,
    Ogg,
    Mp3,
    Flac,
    Wav,
    /// Anything else (AVI, ASF/WMV, MPEG-TS, FLV …), by `ffprobe`'s name.
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoStream {
    pub index: u32,
    pub codec: String,
    pub profile: Option<String>,
    pub level: Option<i64>,
    pub pix_fmt: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// PQ or HLG: a conversion must tone-map it (M2-4).
    pub hdr: bool,
    /// Cover art inside an audio file, not a video.
    pub still: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioStream {
    pub index: u32,
    pub codec: String,
    pub profile: Option<String>,
    pub channels: Option<u32>,
    pub language: Option<String>,
    pub title: Option<String>,
    pub default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubtitleStream {
    pub index: u32,
    pub codec: String,
    pub language: Option<String>,
    pub title: Option<String>,
    /// Pictures (PGS, VobSub, DVB): burned in when converting, not shown as text (FR-19).
    pub image: bool,
}

/// What `ffprobe` found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe {
    pub container: Container,
    pub duration_ms: Option<u64>,
    pub video: Vec<VideoStream>,
    pub audio: Vec<AudioStream>,
    pub subtitles: Vec<SubtitleStream>,
}

/// The arguments that make `ffprobe` print what [`parse`] reads. `-v error` keeps stderr for
/// real errors; the file name comes last.
#[must_use]
pub fn probe_args(path: &Path) -> Vec<String> {
    [
        "-v",
        "error",
        "-print_format",
        "json",
        "-show_format",
        "-show_streams",
        "--",
    ]
    .into_iter()
    .map(str::to_owned)
    .chain(std::iter::once(path.to_string_lossy().into_owned()))
    .collect()
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key)?.as_str().map(str::to_owned)
}

fn number(value: &Value, key: &str) -> Option<i64> {
    let found = value.get(key)?;
    found.as_i64().or_else(|| found.as_str()?.parse().ok())
}

fn tag(stream: &Value, key: &str) -> Option<String> {
    // Tag names differ in case between muxers (`language`, `LANGUAGE`).
    stream
        .get("tags")?
        .as_object()?
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .and_then(|(_, found)| found.as_str().map(str::to_owned))
}

fn flag(stream: &Value, key: &str) -> bool {
    stream
        .get("disposition")
        .and_then(|disposition| number(disposition, key))
        == Some(1)
}

fn container(format: &Value) -> Container {
    let names = text(format, "format_name").unwrap_or_default();
    let has = |name: &str| names.split(',').any(|part| part == name);
    if has("mov") || has("mp4") {
        // The family is one demuxer; the brand says which file it is ("qt  " is QuickTime).
        return match tag(format, "major_brand").as_deref() {
            Some(brand) if brand.trim() == "qt" => Container::Mov,
            _ => Container::Mp4,
        };
    }
    if has("matroska") || has("webm") {
        return Container::Matroska;
    }
    if has("ogg") {
        return Container::Ogg;
    }
    if has("mp3") {
        return Container::Mp3;
    }
    if has("flac") {
        return Container::Flac;
    }
    if has("wav") {
        return Container::Wav;
    }
    Container::Other(names)
}

/// Whether a subtitle codec is a picture, which can't be turned into text.
fn is_image_subtitle(codec: &str) -> bool {
    matches!(
        codec,
        "hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle" | "xsub" | "pgssub" | "dvdsub"
    )
}

/// Reads `ffprobe -print_format json -show_format -show_streams`.
///
/// # Errors
/// When the text isn't JSON or has no `format`.
pub fn parse(json: &str) -> Result<Probe, ProbeError> {
    let root: Value = serde_json::from_str(json)?;
    let format = root.get("format").ok_or(ProbeError::NoFormat)?;
    let mut probe = Probe {
        container: container(format),
        duration_ms: text(format, "duration")
            .and_then(|seconds| seconds.parse::<f64>().ok())
            .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
            .map(|seconds| (seconds * 1000.0).round() as u64),
        video: Vec::new(),
        audio: Vec::new(),
        subtitles: Vec::new(),
    };
    let streams = root.get("streams").and_then(Value::as_array);
    for stream in streams.into_iter().flatten() {
        let (Some(kind), Some(codec)) = (text(stream, "codec_type"), text(stream, "codec_name"))
        else {
            continue;
        };
        let index = number(stream, "index")
            .and_then(|index| u32::try_from(index).ok())
            .unwrap_or_default();
        let size = |key| number(stream, key).and_then(|value| u32::try_from(value).ok());
        match kind.as_str() {
            "video" => probe.video.push(VideoStream {
                index,
                hdr: matches!(
                    text(stream, "color_transfer").as_deref(),
                    Some("smpte2084" | "arib-std-b67")
                ),
                still: flag(stream, "attached_pic"),
                profile: text(stream, "profile"),
                level: number(stream, "level"),
                pix_fmt: text(stream, "pix_fmt"),
                width: size("width"),
                height: size("height"),
                codec,
            }),
            "audio" => probe.audio.push(AudioStream {
                index,
                profile: text(stream, "profile"),
                channels: size("channels"),
                language: tag(stream, "language").filter(|language| language != "und"),
                title: tag(stream, "title"),
                default: flag(stream, "default"),
                codec,
            }),
            "subtitle" => probe.subtitles.push(SubtitleStream {
                index,
                image: is_image_subtitle(&codec),
                language: tag(stream, "language").filter(|language| language != "und"),
                title: tag(stream, "title"),
                codec,
            }),
            _ => {}
        }
    }
    Ok(probe)
}

impl Probe {
    /// The picture that plays: the first video stream that isn't cover art.
    #[must_use]
    pub fn main_video(&self) -> Option<&VideoStream> {
        self.video.iter().find(|video| !video.still)
    }

    /// The track that plays when none is chosen: the one marked default, else the first.
    #[must_use]
    pub fn main_audio(&self) -> Option<&AudioStream> {
        self.audio
            .iter()
            .find(|audio| audio.default)
            .or(self.audio.first())
    }
}

/// The codec names a type's `codecs` parameter may use for one `ffprobe` codec.
fn families(codec: &str) -> &'static [&'static str] {
    match codec {
        "h264" => &["avc1", "avc3"],
        "hevc" => &["hvc1", "hev1"],
        "av1" => &["av01"],
        "vp9" => &["vp09", "vp9"],
        "vp8" => &["vp8"],
        "theora" => &["theora"],
        "mpeg4" => &["mp4v.20"],
        "aac" => &["mp4a.40"],
        "mp3" => &["mp3", "mp4a.6b", "mp4a.69"],
        "opus" => &["opus"],
        "vorbis" => &["vorbis"],
        "flac" => &["flac"],
        "alac" => &["alac"],
        "ac3" => &["ac-3"],
        "eac3" => &["ec-3"],
        _ => &[],
    }
}

/// A type as the view reports it, split into its media type and codecs.
fn split(entry: &str) -> (String, Vec<String>) {
    let mut parts = entry.split(';');
    let kind = parts.next().unwrap_or_default().trim().to_ascii_lowercase();
    let codecs = parts
        .filter_map(|parameter| {
            let (name, value) = parameter.split_once('=')?;
            name.trim().eq_ignore_ascii_case("codecs").then(|| {
                value
                    .trim()
                    .trim_matches('"')
                    .split(',')
                    .map(|codec| codec.trim().to_ascii_lowercase())
                    .collect()
            })
        })
        .next()
        .unwrap_or_default();
    (kind, codecs)
}

fn names_family(entry: &str, family: &str) -> bool {
    entry == family
        || entry
            .strip_prefix(family)
            .is_some_and(|rest| rest.starts_with('.'))
}

/// Types that name their one codec: an element reports `audio/flac` with no `codecs`.
const IMPLIED: &[&str] = &[
    "audio/mpeg",
    "audio/mp3",
    "audio/flac",
    "audio/x-flac",
    "audio/wav",
    "audio/x-wav",
    "audio/wave",
];

/// Whether `list` has `codec` inside one of the types `kinds`.
fn lists(list: &[String], kinds: &[&str], codec: &str) -> bool {
    let wanted = families(codec);
    list.iter().any(|entry| {
        let (kind, codecs) = split(entry);
        kinds.contains(&kind.as_str())
            && if codecs.is_empty() {
                IMPLIED.contains(&kind.as_str())
            } else {
                codecs
                    .iter()
                    .any(|named| wanted.iter().any(|family| names_family(named, family)))
            }
    })
}

/// What a webview plays of H.264: 8-bit 4:2:0 in the profiles it knows. `ffprobe` says "High 10"
/// or "High 4:2:2" for the rest, which `avc1` alone can't tell apart.
fn webview_h264(video: &VideoStream) -> bool {
    let profile_ok = video.profile.as_deref().is_none_or(|profile| {
        matches!(
            profile,
            "Baseline" | "Constrained Baseline" | "Main" | "Extended" | "High"
        )
    });
    let pix_ok = video
        .pix_fmt
        .as_deref()
        .is_none_or(|pix| matches!(pix, "yuv420p" | "yuvj420p"));
    profile_ok && pix_ok
}

fn video_playable(video: &VideoStream) -> bool {
    video.codec != "h264" || webview_h264(video)
}

/// The types a file of this container is offered to an element as, best first.
fn direct_kinds(container: &Container, has_video: bool, webm_only: bool) -> Vec<&'static str> {
    let (video, audio) = (has_video, !has_video);
    match container {
        Container::Mp4 if video => vec!["video/mp4"],
        Container::Mp4 => vec!["audio/mp4", "audio/x-m4a"],
        Container::Mov => vec!["video/quicktime"],
        Container::Matroska if video && webm_only => vec!["video/webm", "video/x-matroska"],
        Container::Matroska if video => vec!["video/x-matroska"],
        Container::Matroska if webm_only => vec!["audio/webm", "audio/x-matroska"],
        Container::Matroska => vec!["audio/x-matroska"],
        Container::Ogg if video => vec!["video/ogg"],
        Container::Ogg if audio => vec!["audio/ogg"],
        Container::Mp3 => vec!["audio/mpeg", "audio/mp3"],
        Container::Flac => vec!["audio/flac", "audio/x-flac"],
        Container::Wav => vec!["audio/wav", "audio/x-wav", "audio/wave"],
        _ => Vec::new(),
    }
}

/// What the file needs from the player: the codecs of the stream that plays.
fn wanted(probe: &Probe) -> Vec<&str> {
    let mut codecs: Vec<&str> = probe
        .main_video()
        .map(|v| v.codec.as_str())
        .into_iter()
        .collect();
    codecs.extend(probe.main_audio().map(|audio| audio.codec.as_str()));
    codecs
}

/// The audio and video codecs a WebM file may hold.
fn is_webm_codec(codec: &str) -> bool {
    matches!(codec, "vp8" | "vp9" | "av1" | "opus" | "vorbis")
}

/// The media type and codecs of an MP4 made by `-c copy`, for `addSourceBuffer`.
fn fragmented_type(probe: &Probe, has_video: bool) -> String {
    let mut codecs = Vec::new();
    if let Some(video) = probe.main_video() {
        codecs.push(codec_string(
            &video.codec,
            video.profile.as_deref(),
            video.level,
        ));
    }
    if let Some(audio) = probe.main_audio() {
        codecs.push(codec_string(&audio.codec, audio.profile.as_deref(), None));
    }
    let kind = if has_video { "video/mp4" } else { "audio/mp4" };
    format!("{kind}; codecs=\"{}\"", codecs.join(","))
}

/// The RFC 6381 name of a stream, as far as `ffprobe` tells it. Webviews check the family and
/// the level, not every flag, so a close name does.
fn codec_string(codec: &str, profile: Option<&str>, level: Option<i64>) -> String {
    match codec {
        "h264" => {
            let (idc, constraints) = match profile {
                Some("Baseline") => (0x42, 0x00),
                Some("Constrained Baseline") => (0x42, 0xC0),
                Some("Main") => (0x4D, 0x00),
                Some("Extended") => (0x58, 0x00),
                _ => (0x64, 0x00),
            };
            format!(
                "avc1.{idc:02X}{constraints:02X}{:02X}",
                level.unwrap_or(40) & 0xFF
            )
        }
        "hevc" => {
            let (profile_id, compatibility) = if profile == Some("Main 10") {
                (2, 4)
            } else {
                (1, 6)
            };
            format!(
                "hvc1.{profile_id}.{compatibility}.L{}.B0",
                level.unwrap_or(120)
            )
        }
        "av1" => "av01.0.08M.08".to_owned(),
        "vp9" => "vp09.00.10.08".to_owned(),
        "aac" if profile == Some("HE-AAC") => "mp4a.40.5".to_owned(),
        "aac" => "mp4a.40.2".to_owned(),
        "mp3" => "mp3".to_owned(),
        "ac3" => "ac-3".to_owned(),
        "eac3" => "ec-3".to_owned(),
        other => other.to_owned(),
    }
}

/// What a conversion makes: H.264 and AAC in fragmented MP4.
const TRANSCODE_TYPE: &str = "video/mp4; codecs=\"avc1.640028,mp4a.40.2\"";
const TRANSCODE_AUDIO_TYPE: &str = "audio/mp4; codecs=\"mp4a.40.2\"";

/// How a file is played, and the type the player is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub plan: Plan,
    /// For `direct` the container's type, for the others the type of the stream to append.
    pub mime: String,
}

/// Chooses the plan for a probed file (FR-16): direct if an element plays it, else remux if the
/// codecs can be appended as they are, else transcode.
///
/// # Errors
/// [`Unsupported`] when the file has nothing to play, or the viewer can't take a converted
/// stream.
pub fn plan(probe: &Probe, caps: &Caps) -> Result<Decision, Unsupported> {
    plan_inside(probe, caps, true, true)
}

/// The tracks the viewer picked: stream indexes in the file, as the protocol's `audioTrack` and
/// `subtitle` (FR-19). `None` is the file's own choice (the default audio, no subtitles).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Choice {
    pub audio: Option<u32>,
    pub subtitle: Option<u32>,
}

impl Probe {
    /// The same file with `index` as the audio that plays, if it is an audio stream of it.
    #[must_use]
    pub fn with_audio(&self, index: u32) -> Self {
        let mut chosen = self.clone();
        if chosen.audio.iter().any(|audio| audio.index == index) {
            for audio in &mut chosen.audio {
                audio.default = audio.index == index;
            }
        }
        chosen
    }

    /// The picture subtitle to draw into a conversion: the chosen track, if it is an image one.
    #[must_use]
    pub fn burn(&self, choice: &Choice) -> Option<u32> {
        let wanted = choice.subtitle?;
        self.subtitles
            .iter()
            .find(|subtitle| subtitle.index == wanted && subtitle.image)
            .map(|subtitle| subtitle.index)
    }
}

/// [`plan`] for a file with tracks chosen (FR-19): the chosen audio is the one the codecs are
/// checked for, and a file an element plays by itself is converted when the choice can't reach
/// it, because an element plays the file's default audio only (another audio track needs a
/// remux, which maps it) and a picture subtitle is drawn into the video only by a transcode.
///
/// # Errors
/// As [`plan`].
pub fn plan_with(probe: &Probe, caps: &Caps, choice: &Choice) -> Result<Decision, Unsupported> {
    let other_audio = choice.audio.is_some_and(|audio| {
        probe.audio.iter().any(|stream| stream.index == audio)
            && probe.main_audio().is_some_and(|main| main.index != audio)
    });
    let probe_for = match choice.audio {
        Some(audio) => probe.with_audio(audio),
        None => probe.clone(),
    };
    if probe.burn(choice).is_some() {
        return plan_inside(&probe_for, caps, false, false);
    }
    plan_inside(&probe_for, caps, !other_audio, true)
}

fn plan_inside(
    probe: &Probe,
    caps: &Caps,
    allow_direct: bool,
    allow_remux: bool,
) -> Result<Decision, Unsupported> {
    let video = probe.main_video();
    let audio = probe.main_audio();
    if video.is_none() && audio.is_none() {
        return Err(Unsupported::NoStreams);
    }
    let has_video = video.is_some();
    let codecs = wanted(probe);
    let mse_kinds: &[&str] = if has_video {
        &["video/mp4"]
    } else {
        &["audio/mp4"]
    };
    let ready = video.is_none_or(video_playable);
    if ready {
        let webm_only = codecs.iter().all(|codec| is_webm_codec(codec));
        let kinds = if allow_direct {
            direct_kinds(&probe.container, has_video, webm_only)
        } else {
            Vec::new()
        };
        for kind in kinds {
            if codecs.iter().all(|codec| lists(&caps.mime, &[kind], codec)) {
                return Ok(Decision {
                    plan: Plan::Direct,
                    mime: kind.to_owned(),
                });
            }
        }
        if allow_remux
            && codecs
                .iter()
                .all(|codec| lists(&caps.mse, mse_kinds, codec))
        {
            return Ok(Decision {
                plan: Plan::Remux,
                mime: fragmented_type(probe, has_video),
            });
        }
    }
    // A conversion plays whatever FFmpeg reads, if the viewer can append what it makes.
    let target = if has_video {
        TRANSCODE_TYPE
    } else {
        TRANSCODE_AUDIO_TYPE
    };
    let mut needs = Vec::new();
    if has_video {
        needs.push("h264");
    }
    if audio.is_some() {
        needs.push("aac");
    }
    if needs.iter().all(|codec| lists(&caps.mse, mse_kinds, codec)) {
        return Ok(Decision {
            plan: Plan::Transcode,
            mime: target.to_owned(),
        });
    }
    Err(Unsupported::NoConversionTarget)
}

/// Without `ffprobe`: a file whose container an element plays at all is tried directly, as
/// before FFmpeg existed; anything else can't be played. `extension` is lower case, no dot.
#[must_use]
pub fn plan_unprobed(extension: &str, is_video: bool, caps: &Caps) -> Option<Decision> {
    let kinds: &[&str] = match (extension, is_video) {
        ("mp4" | "m4v", true) => &["video/mp4"],
        ("mov", true) => &["video/quicktime"],
        ("webm", true) => &["video/webm"],
        ("ogv" | "ogg", true) => &["video/ogg"],
        ("mp3", false) => &["audio/mpeg", "audio/mp3"],
        ("m4a" | "aac", false) => &["audio/mp4", "audio/x-m4a", "audio/aac"],
        ("flac", false) => &["audio/flac", "audio/x-flac"],
        ("wav", false) => &["audio/wav", "audio/x-wav", "audio/wave"],
        ("ogg" | "oga" | "opus", false) => &["audio/ogg"],
        _ => return None,
    };
    kinds
        .iter()
        .find(|kind| caps.mime.iter().any(|entry| split(entry).0 == **kind))
        .map(|kind| Decision {
            plan: Plan::Direct,
            mime: (*kind).to_owned(),
        })
}

/// What a remux copies: the streams to map (by index in the file) and where to start.
#[derive(Debug, Clone, PartialEq)]
pub struct Remux<'a> {
    pub path: &'a Path,
    /// Seconds into the file; `None` or zero starts at the beginning.
    pub start: Option<f64>,
    pub video: u32,
    pub audio: Option<u32>,
}

/// The arguments that copy the chosen streams into fragmented MP4 on stdout (FR-16).
///
/// `-ss` comes before `-i` so FFmpeg seeks in the container instead of reading up to the time.
/// `frag_keyframe+empty_moov+default_base_moof` is what lets Media Source Extensions take the
/// output while FFmpeg is still writing it. Subtitles and data streams are left out: text
/// subtitles are served as WebVTT (M2-7) and the rest can't go into a fragmented MP4 as is.
#[must_use]
pub fn remux_args(remux: &Remux<'_>) -> Vec<String> {
    let mut args: Vec<String> = ["-v", "error", "-nostdin"]
        .iter()
        .map(|arg| (*arg).to_owned())
        .collect();
    if let Some(start) = remux
        .start
        .filter(|start| start.is_finite() && *start > 0.0)
    {
        args.push("-ss".into());
        args.push(format!("{start:.3}"));
    }
    args.push("-i".into());
    args.push(remux.path.to_string_lossy().into_owned());
    args.push("-map".into());
    args.push(format!("0:{}", remux.video));
    if let Some(audio) = remux.audio {
        args.push("-map".into());
        args.push(format!("0:{audio}"));
    }
    for arg in [
        "-c",
        "copy",
        "-sn",
        "-dn",
        "-movflags",
        "frag_keyframe+empty_moov+default_base_moof",
        "-f",
        "mp4",
        "pipe:1",
    ] {
        args.push(arg.into());
    }
    args
}

/// Cap on what a client may ask for as a start time, so `-ss 1e308` isn't passed on.
pub const MAX_START_SECONDS: f64 = 86_400.0 * 7.0;
