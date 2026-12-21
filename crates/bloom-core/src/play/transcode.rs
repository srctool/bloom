// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! The live transcode (FR-16, NFR-7, NFR-8): which H.264 encoder to use, the arguments that
//! convert a file into fragmented MP4 on stdout, the HDR tone-mapping chain, the quality ladder
//! and the reading of `-progress` that decides when to step down it.
//!
//! Like the rest of [`crate::play`] this is pure. The sidecar runs the programs; what FFmpeg
//! lists and what it printed come in as text. Hardware encoders can only be checked by hand on a
//! machine that has the hardware (Q10 of the M2 plan), so what is tested here is the arguments,
//! and which encoder a given list of encoders, hardware methods and results picks.

use std::path::Path;

/// The operating system, as far as the encoder preference goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    MacOs,
    Windows,
    Linux,
}

impl Os {
    /// The system Bloom runs on; anything that isn't macOS or Windows is treated as Linux.
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

/// An H.264 encoder Bloom knows how to drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoder {
    VideoToolbox,
    Nvenc,
    Qsv,
    Amf,
    Vaapi,
    /// `libx264`: GPL, so not in the pinned LGPL builds, but common in a system FFmpeg.
    X264,
    /// `libopenh264`: BSD, what an LGPL build without hardware has.
    OpenH264,
}

impl Encoder {
    /// FFmpeg's name for it (`-c:v`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::VideoToolbox => "h264_videotoolbox",
            Self::Nvenc => "h264_nvenc",
            Self::Qsv => "h264_qsv",
            Self::Amf => "h264_amf",
            Self::Vaapi => "h264_vaapi",
            Self::X264 => "libx264",
            Self::OpenH264 => "libopenh264",
        }
    }

    /// Runs on a GPU or a media engine.
    #[must_use]
    pub const fn hardware(self) -> bool {
        !matches!(self, Self::X264 | Self::OpenH264)
    }

    /// The `-hwaccels` entry the encoder needs to be there, if it needs one. A listed encoder
    /// doesn't mean the machine has the hardware (an NVENC build on a laptop with no NVIDIA
    /// card lists it too); the same entry is a cheap first filter, and a test encode the last.
    const fn hwaccel(self) -> Option<&'static str> {
        match self {
            Self::VideoToolbox => Some("videotoolbox"),
            Self::Nvenc => Some("cuda"),
            Self::Qsv => Some("qsv"),
            Self::Vaapi => Some("vaapi"),
            // AMF has no `-hwaccels` entry of its own; D3D11 is what it sits next to.
            Self::Amf => Some("d3d11va"),
            Self::X264 | Self::OpenH264 => None,
        }
    }

    /// The frame format the encoder takes; hardware encoders want NV12.
    const fn pixel_format(self) -> &'static str {
        match self {
            Self::X264 | Self::OpenH264 => "yuv420p",
            _ => "nv12",
        }
    }
}

/// Encoders in the order they are tried on an OS: hardware first, then software.
#[must_use]
pub const fn preference(os: Os) -> &'static [Encoder] {
    match os {
        Os::MacOs => &[Encoder::VideoToolbox, Encoder::X264, Encoder::OpenH264],
        Os::Windows => &[
            Encoder::Nvenc,
            Encoder::Qsv,
            Encoder::Amf,
            Encoder::X264,
            Encoder::OpenH264,
        ],
        Os::Linux => &[
            Encoder::Nvenc,
            Encoder::Vaapi,
            Encoder::Qsv,
            Encoder::X264,
            Encoder::OpenH264,
        ],
    }
}

/// What this FFmpeg offers: `-encoders`, `-hwaccels` and `-filters`, as names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offered {
    pub encoders: Vec<String>,
    pub hwaccels: Vec<String>,
    pub filters: Vec<String>,
}

/// The arguments for the three listings.
pub const LIST_ENCODERS: &[&str] = &["-hide_banner", "-encoders"];
pub const LIST_HWACCELS: &[&str] = &["-hide_banner", "-hwaccels"];
pub const LIST_FILTERS: &[&str] = &["-hide_banner", "-filters"];

/// Reads `ffmpeg -encoders`: a header, a line of `------`, then `<flags> <name> <description>`.
#[must_use]
pub fn parse_encoders(text: &str) -> Vec<String> {
    listing(text, true)
}

/// Reads `ffmpeg -filters`, which lists the same way (`<flags> <name> <io> <description>`).
#[must_use]
pub fn parse_filters(text: &str) -> Vec<String> {
    listing(text, true)
}

fn listing(text: &str, after_rule: bool) -> Vec<String> {
    let mut lines = text.lines();
    if after_rule {
        // Everything up to and including the line of dashes is the legend.
        for line in lines.by_ref() {
            if line.trim_start().starts_with("---") {
                break;
            }
        }
    }
    lines
        .filter_map(|line| line.split_whitespace().nth(1).map(str::to_owned))
        .collect()
}

/// Reads `ffmpeg -hwaccels`: a header, then one method a line.
#[must_use]
pub fn parse_hwaccels(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.ends_with(':'))
        .map(str::to_owned)
        .collect()
}

impl Offered {
    /// The encoders to try on `os`, best first: those the FFmpeg lists, and for a hardware
    /// encoder only if its hardware method is listed too.
    #[must_use]
    pub fn candidates(&self, os: Os) -> Vec<Encoder> {
        preference(os)
            .iter()
            .copied()
            .filter(|encoder| self.encoders.iter().any(|name| name == encoder.name()))
            .filter(|encoder| {
                encoder.hwaccel().is_none_or(|method| {
                    // A list that can't be read doesn't rule hardware out: the test encode will.
                    self.hwaccels.is_empty() || self.hwaccels.iter().any(|name| name == method)
                })
            })
            .collect()
    }

    /// Whether the tone-mapping chain's `zscale` and `tonemap` filters are there.
    #[must_use]
    pub fn tonemaps(&self) -> bool {
        ["zscale", "tonemap"]
            .iter()
            .all(|filter| self.filters.iter().any(|name| name == filter))
    }
}

/// How sharp the picture is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    /// The file's own size.
    Source,
    P1080,
    P720,
}

impl Quality {
    /// The word the protocol uses.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::P1080 => "1080p",
            Self::P720 => "720p",
        }
    }

    /// Where a transcode starts: the file's size up to 1080 lines, 1080p above that.
    #[must_use]
    pub fn first(source_height: Option<u32>) -> Self {
        if source_height.is_some_and(|height| height > 1080) {
            Self::P1080
        } else {
            Self::Source
        }
    }

    /// The next step down when the machine can't keep up, or `None` at the bottom. A step that
    /// wouldn't make the picture smaller (1080p of a 720-line file) is skipped.
    #[must_use]
    pub fn lower(self, source_height: Option<u32>) -> Option<Self> {
        let taller_than = |lines: u32| source_height.is_none_or(|height| height > lines);
        match self {
            Self::Source if taller_than(1080) => Some(Self::P1080),
            Self::Source | Self::P1080 if taller_than(720) => Some(Self::P720),
            _ => None,
        }
    }

    /// Lines of the picture sent out, when it is scaled; `None` leaves the size alone.
    const fn scaled_to(self) -> Option<u32> {
        match self {
            Self::Source => None,
            Self::P1080 => Some(1080),
            Self::P720 => Some(720),
        }
    }
}

/// Video bitrate in kbit/s for a picture of `lines` lines: the hardware encoders and OpenH264
/// have no constant-quality mode.
const fn bitrate(lines: u32) -> u32 {
    match lines {
        2160.. => 20_000,
        1440.. => 12_000,
        1080.. => 8_000,
        720.. => 5_000,
        _ => 2_500,
    }
}

/// What a conversion makes of a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Transcode<'a> {
    pub path: &'a Path,
    /// Seconds into the file; `None` or zero starts at the beginning.
    pub start: Option<f64>,
    /// The video stream; `None` for an audio file (no encoder is used then).
    pub video: Option<u32>,
    pub audio: Option<u32>,
    pub encoder: Encoder,
    pub quality: Quality,
    /// Lines of the source, to size the bitrate when the picture isn't scaled.
    pub source_height: Option<u32>,
    /// PQ or HLG: converted to SDR with the tone-mapping chain.
    pub hdr: bool,
    /// An image subtitle stream (PGS, VobSub) to draw into the picture. Which stream is chosen
    /// is M2-7's; this is the argument that does it.
    pub burn: Option<u32>,
}

/// PQ or HLG to SDR BT.709 (Hable, no desaturation): into linear light, to the SDR primaries,
/// tone-map in float, back to BT.709 limited range. Needs `zscale` (zimg) in the FFmpeg.
const TONE_MAP: &[&str] = &[
    "zscale=t=linear:npl=100",
    "format=gbrpf32le",
    "zscale=p=bt709",
    "tonemap=tonemap=hable:desat=0",
    "zscale=t=bt709:m=bt709:r=tv",
];

/// The video filters, in the order they run: scale (cheapest first, before the float
/// conversions), tone map, then the frame format the encoder takes.
#[must_use]
pub fn video_filters(transcode: &Transcode<'_>) -> Vec<String> {
    let mut filters = Vec::new();
    if let Some(lines) = transcode.quality.scaled_to() {
        // `-2` keeps the width even, which H.264 needs.
        filters.push(format!("scale=-2:{lines}"));
    }
    if transcode.hdr {
        filters.extend(TONE_MAP.iter().map(|filter| (*filter).to_owned()));
    }
    filters.push(format!("format={}", transcode.encoder.pixel_format()));
    if transcode.encoder == Encoder::Vaapi {
        filters.push("hwupload".to_owned());
    }
    filters
}

/// Lines of the picture that comes out.
fn output_lines(transcode: &Transcode<'_>) -> u32 {
    transcode
        .quality
        .scaled_to()
        .or(transcode.source_height)
        .unwrap_or(1080)
}

/// The VA-API render node: the first one, which is the GPU on a machine with one.
const VAAPI_DEVICE: &str = "/dev/dri/renderD128";

fn encoder_options(encoder: Encoder, lines: u32) -> Vec<String> {
    let rate = format!("{}k", bitrate(lines));
    let mut args: Vec<&str> = vec!["-c:v", encoder.name()];
    match encoder {
        // `allow_sw 0` makes a machine without the media engine fail, so the test encode says so.
        Encoder::VideoToolbox => args.extend(["-allow_sw", "0", "-realtime", "1", "-b:v", &rate]),
        Encoder::Nvenc => args.extend(["-preset", "p4", "-b:v", &rate]),
        Encoder::Qsv => args.extend(["-preset", "veryfast", "-b:v", &rate]),
        Encoder::Amf => args.extend(["-usage", "transcoding", "-quality", "speed", "-b:v", &rate]),
        Encoder::Vaapi | Encoder::OpenH264 => args.extend(["-b:v", &rate]),
        Encoder::X264 => args.extend(["-preset", "veryfast", "-crf", "23"]),
    }
    if !matches!(encoder, Encoder::OpenH264) {
        args.extend(["-profile:v", "high"]);
    }
    args.into_iter().map(str::to_owned).collect()
}

/// Seconds between keyframes, and so the length of a fragment: a fragment can't be sent before
/// it is complete, so this is also how long the first picture waits.
const KEYFRAME_SECONDS: u32 = 1;

/// The arguments that convert the chosen streams into fragmented MP4 on stdout (FR-16).
///
/// - `-ss` before `-i`, so a seek is a container seek.
/// - `-readrate 2` reads the file at twice the speed it plays: far enough ahead to fill the
///   viewer's buffer, but not so far that the whole file waits in the sidecar, since the host
///   can't slow a program's output down. It also caps `speed` in `-progress` at about 2.
/// - `-progress pipe:2` prints progress blocks to stderr, where [`parse_progress`] reads them;
///   `-v error` keeps real errors the only other thing there.
#[must_use]
pub fn transcode_args(transcode: &Transcode<'_>) -> Vec<String> {
    let mut args: Vec<String> = [
        "-v",
        "error",
        "-nostdin",
        "-progress",
        "pipe:2",
        "-nostats",
        "-stats_period",
        "0.5",
        "-readrate",
        "2",
    ]
    .iter()
    .map(|arg| (*arg).to_owned())
    .collect();
    if transcode.video.is_some() && transcode.encoder == Encoder::Vaapi {
        args.extend(["-vaapi_device".to_owned(), VAAPI_DEVICE.to_owned()]);
    }
    if let Some(start) = transcode
        .start
        .filter(|start| start.is_finite() && *start > 0.0)
    {
        args.push("-ss".into());
        args.push(format!("{start:.3}"));
    }
    args.push("-i".into());
    args.push(transcode.path.to_string_lossy().into_owned());
    if let Some(video) = transcode.video {
        let chain = video_filters(transcode).join(",");
        if let Some(subtitle) = transcode.burn {
            // The picture subtitle is a stream of its own to draw over the video before the rest.
            args.push("-filter_complex".into());
            args.push(format!(
                "[0:{video}][0:{subtitle}]overlay=eof_action=pass[burned];[burned]{chain}[v]"
            ));
            args.push("-map".into());
            args.push("[v]".into());
        } else {
            args.push("-map".into());
            args.push(format!("0:{video}"));
            args.push("-vf".into());
            args.push(chain);
        }
        args.extend(encoder_options(transcode.encoder, output_lines(transcode)));
        args.push("-force_key_frames".into());
        args.push(format!("expr:gte(t,n_forced*{KEYFRAME_SECONDS})"));
    } else {
        args.push("-vn".into());
    }
    if let Some(audio) = transcode.audio {
        args.push("-map".into());
        args.push(format!("0:{audio}"));
        // Stereo AAC: a surround mix in a fragment is more than a webview's decoder takes.
        for arg in ["-c:a", "aac", "-b:a", "192k", "-ac", "2"] {
            args.push(arg.into());
        }
    } else {
        args.push("-an".into());
    }
    for arg in [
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

/// The arguments for a one-frame test encode with `encoder`: whether the machine can really
/// use it, which the encoder list can't say.
#[must_use]
pub fn check_args(encoder: Encoder) -> Vec<String> {
    let mut args: Vec<String> = ["-v", "error", "-nostdin"]
        .iter()
        .map(|arg| (*arg).to_owned())
        .collect();
    if encoder == Encoder::Vaapi {
        args.extend(["-vaapi_device".to_owned(), VAAPI_DEVICE.to_owned()]);
    }
    let mut filters = vec![format!("format={}", encoder.pixel_format())];
    if encoder == Encoder::Vaapi {
        filters.push("hwupload".to_owned());
    }
    args.extend(
        [
            "-f",
            "lavfi",
            "-i",
            // Big enough for every hardware encoder's smallest size.
            "color=c=black:s=640x360:d=0.1",
            "-frames:v",
            "1",
            "-vf",
        ]
        .map(str::to_owned),
    );
    args.push(filters.join(","));
    args.extend(["-c:v", encoder.name(), "-f", "null", "-"].map(str::to_owned));
    args
}

/// One line of `-progress` output.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ProgressLine {
    /// `speed=1.52x`: media seconds made per second; `None` for `N/A`.
    Speed(Option<f64>),
    /// `out_time_us=…`: how far into the output FFmpeg is, in seconds.
    Time(f64),
    /// `progress=continue` or `progress=end`: a block is complete.
    BlockEnd,
    /// Any other key of the block.
    Other,
}

/// The keys of a `-progress` block that carry nothing Bloom reads.
const PROGRESS_KEYS: &[&str] = &[
    "frame",
    "fps",
    "bitrate",
    "total_size",
    "out_time_ms",
    "out_time",
    "dup_frames",
    "drop_frames",
];

/// Reads one line of stderr. `None` when it isn't part of a progress block (an error message).
#[must_use]
pub fn parse_progress(line: &str) -> Option<ProgressLine> {
    let (key, value) = line.trim().split_once('=')?;
    let value = value.trim();
    Some(match key {
        "speed" => ProgressLine::Speed(value.trim_end_matches('x').trim().parse().ok()),
        "out_time_us" => match value.parse::<i64>() {
            Ok(micros) if micros >= 0 => ProgressLine::Time(micros as f64 / 1_000_000.0),
            _ => ProgressLine::Other,
        },
        "progress" => ProgressLine::BlockEnd,
        key if PROGRESS_KEYS.contains(&key) || key.starts_with("stream_") => ProgressLine::Other,
        _ => return None,
    })
}

/// Output time before the speed counts: the first seconds include FFmpeg starting up and the
/// encoder filling its look-ahead, which FFmpeg's average speed carries for a while.
pub const WARM_UP_SECONDS: f64 = 5.0;
/// What the machine must keep up with: one second made per second played.
pub const REQUIRED_SPEED: f64 = 1.0;
/// Blocks in a row (half a second each) below [`REQUIRED_SPEED`] that make a verdict, so a
/// single hiccup doesn't drop the picture.
pub const SLOW_BLOCKS: u32 = 4;

/// Whether the machine keeps up, from the blocks of `-progress`. One per run: a new FFmpeg
/// (a seek, a step down) starts a new monitor.
#[derive(Debug, Default)]
pub struct Monitor {
    speed: Option<f64>,
    time: f64,
    slow: u32,
}

impl Monitor {
    /// Feeds one parsed line; true when the run has been too slow for long enough.
    pub fn feed(&mut self, line: ProgressLine) -> bool {
        match line {
            ProgressLine::Speed(speed) => self.speed = speed,
            ProgressLine::Time(seconds) => self.time = seconds,
            ProgressLine::BlockEnd => {
                let slow = self.time >= WARM_UP_SECONDS
                    && self.speed.is_some_and(|speed| speed < REQUIRED_SPEED);
                self.slow = if slow { self.slow + 1 } else { 0 };
                self.speed = None;
                return self.slow >= SLOW_BLOCKS;
            }
            ProgressLine::Other => {}
        }
        false
    }
}
