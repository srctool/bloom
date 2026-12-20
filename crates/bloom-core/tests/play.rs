// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! FR-16: the play plan for each probed file against what each kind of webview reports. The
//! JSON files in `tests/probe` are `ffprobe -print_format json -show_format -show_streams`
//! answers; no FFmpeg is needed here.

#![allow(clippy::unwrap_used)] // helpers outside #[test] functions

use bloom_core::play::{
    Caps, Container, Plan, Unsupported, parse, plan, plan_unprobed, probe_args,
};
use std::path::Path;

fn fixture(name: &str) -> bloom_core::play::Probe {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/probe/{name}.json"));
    parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn caps(mime: &[&str], mse: &[&str]) -> Caps {
    Caps {
        mime: mime.iter().map(|entry| (*entry).to_owned()).collect(),
        mse: mse.iter().map(|entry| (*entry).to_owned()).collect(),
    }
}

/// WebKit on macOS: MP4 and QuickTime with H.264, HEVC and AAC, MP3, FLAC and WAV, no Matroska.
fn webkit() -> Caps {
    caps(
        &[
            "video/mp4; codecs=\"avc1.640028\"",
            "video/mp4; codecs=\"hvc1.1.6.L120.B0\"",
            "video/mp4; codecs=\"mp4a.40.2\"",
            "video/quicktime; codecs=\"avc1.640028\"",
            "video/quicktime; codecs=\"mp4a.40.2\"",
            "audio/mp4; codecs=\"mp4a.40.2\"",
            "audio/mpeg",
            "audio/flac",
            "audio/wav",
        ],
        &[
            "video/mp4; codecs=\"avc1.640028\"",
            "video/mp4; codecs=\"hvc1.1.6.L120.B0\"",
            "video/mp4; codecs=\"mp4a.40.2\"",
            "audio/mp4; codecs=\"mp4a.40.2\"",
        ],
    )
}

/// WebView2 without the HEVC extension: MP4 and WebM, no QuickTime, no HEVC.
fn webview2() -> Caps {
    caps(
        &[
            "video/mp4; codecs=\"avc1.640028\"",
            "video/mp4; codecs=\"mp4a.40.2\"",
            "video/webm; codecs=\"vp8\"",
            "video/webm; codecs=\"vp09.00.10.08\"",
            "video/webm; codecs=\"av01.0.08M.08\"",
            "video/webm; codecs=\"opus\"",
            "video/webm; codecs=\"vorbis\"",
            "video/x-matroska; codecs=\"avc1.640028\"",
            "video/x-matroska; codecs=\"mp4a.40.2\"",
            "audio/mp4; codecs=\"mp4a.40.2\"",
            "audio/mpeg",
            "audio/flac",
            "audio/wav",
            "audio/ogg; codecs=\"opus\"",
        ],
        &[
            "video/mp4; codecs=\"avc1.640028\"",
            "video/mp4; codecs=\"mp4a.40.2\"",
            "audio/mp4; codecs=\"mp4a.40.2\"",
        ],
    )
}

/// WebKitGTK: H.264 and AAC in MP4, WebM and Ogg, no Matroska or QuickTime.
fn webkitgtk() -> Caps {
    caps(
        &[
            "video/mp4; codecs=\"avc1.640028\"",
            "video/mp4; codecs=\"mp4a.40.2\"",
            "video/webm; codecs=\"vp8\"",
            "video/webm; codecs=\"vp09.00.10.08\"",
            "video/webm; codecs=\"opus\"",
            "video/webm; codecs=\"vorbis\"",
            "audio/mpeg",
        ],
        &[
            "video/mp4; codecs=\"avc1.640028\"",
            "video/mp4; codecs=\"mp4a.40.2\"",
            "audio/mp4; codecs=\"mp4a.40.2\"",
        ],
    )
}

type Webview = (&'static str, fn() -> Caps);
const WEBVIEWS: [Webview; 3] = [
    ("webkit", webkit),
    ("webview2", webview2),
    ("webkitgtk", webkitgtk),
];

fn plan_of(name: &str, webview: fn() -> Caps) -> Result<Plan, Unsupported> {
    plan(&fixture(name), &webview()).map(|decision| decision.plan)
}

#[test]
fn fr16_the_plan_for_each_file_in_each_webview() {
    use Plan::{Direct, Remux, Transcode};
    // (fixture, webkit, webview2, webkitgtk)
    let table: &[(&str, Plan, Plan, Plan)] = &[
        // The webview plays it as it is.
        ("mp4_h264_aac", Direct, Direct, Direct),
        ("webm_vp9_opus", Transcode, Direct, Direct),
        // Only the container is the problem: copy the streams.
        ("mkv_h264_aac", Remux, Direct, Remux),
        ("mkv_h264_two_audio_srt", Remux, Direct, Remux),
        ("mov_h264_aac", Direct, Remux, Remux),
        // A codec the webview lacks.
        ("avi_mpeg4", Transcode, Transcode, Transcode),
        ("wmv_vc1_wma", Transcode, Transcode, Transcode),
        ("mov_prores", Transcode, Transcode, Transcode),
        ("mkv_hevc_main10_hdr", Transcode, Transcode, Transcode),
        ("mp4_hevc_main_aac", Direct, Transcode, Transcode),
        ("mp4_h264_ac3", Transcode, Transcode, Transcode),
        // 10-bit H.264 is `avc1` but no webview plays it.
        ("mp4_h264_hi10p_aac", Transcode, Transcode, Transcode),
        // Audio files.
        ("mp3", Direct, Direct, Direct),
        ("flac_with_cover", Direct, Direct, Transcode),
        ("wma", Transcode, Transcode, Transcode),
    ];
    for (name, ..) in table {
        // An unknown fixture name would fail on the read, not as a wrong plan.
        fixture(name);
    }
    for (name, webkit_plan, webview2_plan, gtk_plan) in table {
        let wanted = [webkit_plan, webview2_plan, gtk_plan];
        for ((webview, make), want) in WEBVIEWS.iter().zip(wanted) {
            assert_eq!(plan_of(name, *make), Ok(*want), "{name} in {webview}");
        }
    }
}

#[test]
fn fr16_a_direct_plan_names_the_containers_type_and_a_conversion_the_stream_type() {
    let direct = plan(&fixture("mp4_h264_aac"), &webkit()).unwrap();
    assert_eq!(direct.mime, "video/mp4");
    let webm = plan(&fixture("webm_vp9_opus"), &webview2()).unwrap();
    assert_eq!(webm.mime, "video/webm");
    let remux = plan(&fixture("mkv_h264_aac"), &webkit()).unwrap();
    // High profile (0x64), no constraint flags, level 41 (0x29).
    assert_eq!(remux.mime, "video/mp4; codecs=\"avc1.640029,mp4a.40.2\"");
    let transcode = plan(&fixture("avi_mpeg4"), &webkit()).unwrap();
    assert_eq!(
        transcode.mime,
        "video/mp4; codecs=\"avc1.640028,mp4a.40.2\""
    );
    let hevc = plan(&fixture("mp4_hevc_main_aac"), &webview2());
    assert_eq!(hevc.unwrap().plan, Plan::Transcode);
}

#[test]
fn fr16_a_viewer_that_cannot_append_h264_and_aac_gets_no_conversion() {
    let nothing = caps(&["video/mp4; codecs=\"avc1.640028\""], &[]);
    assert_eq!(
        plan(&fixture("avi_mpeg4"), &nothing),
        Err(Unsupported::NoConversionTarget)
    );
    // What plays directly doesn't need it.
    assert_eq!(
        plan(
            &fixture("mp4_h264_aac"),
            &caps(&["video/mp4; codecs=\"avc1.640028,mp4a.40.2\""], &[])
        )
        .map(|decision| decision.plan),
        Ok(Plan::Direct)
    );
}

#[test]
fn fr16_a_file_with_no_stream_cannot_be_played() {
    assert_eq!(
        plan(&fixture("no_streams"), &webkit()),
        Err(Unsupported::NoStreams)
    );
}

#[test]
fn fr16_the_probe_tells_the_container_streams_and_length() {
    let mkv = fixture("mkv_h264_two_audio_srt");
    assert_eq!(mkv.container, Container::Matroska);
    assert_eq!(mkv.duration_ms, Some(3_600_000));
    assert_eq!(mkv.main_video().unwrap().codec, "h264");
    assert_eq!(mkv.audio.len(), 2);
    assert_eq!(mkv.main_audio().unwrap().language.as_deref(), Some("eng"));
    assert_eq!(mkv.audio[1].title.as_deref(), Some("Francais"));
    assert_eq!(mkv.subtitles.len(), 2);
    assert!(
        !mkv.subtitles[0].image && mkv.subtitles[1].image,
        "SRT is text, PGS is a picture"
    );
    assert_eq!(fixture("mov_h264_aac").container, Container::Mov);
    assert_eq!(fixture("mp4_h264_aac").container, Container::Mp4);
    assert_eq!(
        fixture("avi_mpeg4").container,
        Container::Other("avi".to_owned())
    );
    let hdr = fixture("mkv_hevc_main10_hdr");
    assert!(hdr.main_video().unwrap().hdr);
    assert!(!fixture("mkv_h264_aac").main_video().unwrap().hdr);
    // Cover art in an audio file is not a video.
    let flac = fixture("flac_with_cover");
    assert!(flac.main_video().is_none() && flac.video.len() == 1);
}

#[test]
fn fr16_the_default_audio_track_plays_when_none_is_chosen() {
    let mut probe = fixture("mkv_h264_two_audio_srt");
    assert_eq!(probe.main_audio().unwrap().index, 1);
    probe.audio[0].default = false;
    probe.audio[1].default = true;
    assert_eq!(probe.main_audio().unwrap().index, 2);
}

#[test]
fn fr16_without_ffprobe_only_a_container_the_webview_plays_is_tried() {
    let webkit = webkit();
    assert_eq!(
        plan_unprobed("mp4", true, &webkit).unwrap().mime,
        "video/mp4"
    );
    assert_eq!(
        plan_unprobed("mov", true, &webkit).unwrap().plan,
        Plan::Direct
    );
    assert!(
        plan_unprobed("mov", true, &webview2()).is_none(),
        "QuickTime isn't offered there"
    );
    for extension in ["mkv", "avi", "wmv", "flv", "ts"] {
        assert!(
            plan_unprobed(extension, true, &webkit).is_none(),
            "{extension}"
        );
    }
    assert_eq!(
        plan_unprobed("mp3", false, &webkit).unwrap().mime,
        "audio/mpeg"
    );
    assert!(plan_unprobed("wma", false, &webkit).is_none());
}

#[test]
fn fr16_ffprobe_is_asked_for_json_and_the_file_comes_last() {
    let args = probe_args(Path::new("/p/a b.mkv"));
    assert_eq!(
        args,
        [
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
            "--",
            "/p/a b.mkv"
        ]
    );
}

#[test]
fn fr16_an_answer_that_is_not_ffprobes_is_refused() {
    assert!(parse("not json").is_err());
    assert!(parse("{}").is_err(), "no format");
    // A stream ffprobe knows nothing about (data, attachments) is left out.
    let odd = r#"{"format":{"format_name":"matroska,webm"},"streams":[{"index":0,"codec_type":"attachment","codec_name":"ttf"}]}"#;
    let probe = parse(odd).unwrap();
    assert!(probe.video.is_empty() && probe.audio.is_empty() && probe.subtitles.is_empty());
}

/// Whether `program` runs; the real-FFmpeg tests say so and stop when it doesn't (AGENTS.md §4).
fn available(program: &str) -> bool {
    std::process::Command::new(program)
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[test]
fn fr16_real_ffprobe_reads_a_generated_file_and_its_output_makes_a_plan() {
    if !available("ffmpeg") || !available("ffprobe") {
        eprintln!("skipped: ffmpeg and ffprobe aren't on PATH (they always run in CI)");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("clip.mkv");
    // One second of generated picture and tone, in codecs every FFmpeg build has.
    let made = std::process::Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=160x120:rate=10:duration=1",
        ])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=1"])
        .args(["-c:v", "mpeg4", "-c:a", "aac", "-shortest"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(made.success(), "ffmpeg made the file");

    let output = std::process::Command::new("ffprobe")
        .args(probe_args(&path))
        .output()
        .unwrap();
    assert!(output.status.success(), "ffprobe ran");
    let probe = parse(&String::from_utf8(output.stdout).unwrap()).unwrap();
    assert_eq!(probe.container, Container::Matroska);
    assert_eq!(probe.main_video().unwrap().codec, "mpeg4");
    assert_eq!(probe.main_audio().unwrap().codec, "aac");
    let duration = probe.duration_ms.unwrap();
    assert!(
        (800..=1300).contains(&duration),
        "about one second, got {duration} ms"
    );
    // MPEG-4 Part 2 isn't played by any webview: converted.
    assert_eq!(plan(&probe, &webkit()).unwrap().plan, Plan::Transcode);
}

mod remux {
    use bloom_core::play::{Remux, remux_args};
    use std::path::Path;

    fn args(start: Option<f64>, audio: Option<u32>) -> Vec<String> {
        remux_args(&Remux {
            path: Path::new("/v/a b.mkv"),
            start,
            video: 0,
            audio,
        })
    }

    #[test]
    fn fr16_remux_copies_into_fragmented_mp4_on_stdout() {
        let expected = [
            "-v",
            "error",
            "-nostdin",
            "-i",
            "/v/a b.mkv",
            "-map",
            "0:0",
            "-map",
            "0:1",
            "-c",
            "copy",
            "-sn",
            "-dn",
            "-movflags",
            "frag_keyframe+empty_moov+default_base_moof",
            "-f",
            "mp4",
            "pipe:1",
        ];
        assert_eq!(args(None, Some(1)), expected);
        // zero, negative and not-a-number starts mean the beginning
        assert_eq!(args(Some(0.0), Some(1)), expected);
        assert_eq!(args(Some(-3.0), Some(1)), expected);
        assert_eq!(args(Some(f64::NAN), Some(1)), expected);
    }

    #[test]
    fn fr16_seek_puts_ss_before_the_input() {
        let got = args(Some(61.25), Some(1));
        let ss = got.iter().position(|a| a == "-ss").unwrap();
        let input = got.iter().position(|a| a == "-i").unwrap();
        assert_eq!(got[ss + 1], "61.250");
        assert!(ss < input, "-ss must come before -i: {got:?}");
    }

    #[test]
    fn fr16_video_only_files_map_one_stream() {
        let got = args(None, None);
        assert_eq!(got.iter().filter(|a| *a == "-map").count(), 1);
    }
}
