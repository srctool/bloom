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

mod transcode {
    use bloom_core::play::transcode::{
        Encoder, Monitor, Offered, Os, ProgressLine, Quality, Transcode, check_args,
        parse_encoders, parse_filters, parse_hwaccels, parse_progress, preference, transcode_args,
        video_filters,
    };
    use std::path::Path;

    fn job(encoder: Encoder) -> Transcode<'static> {
        Transcode {
            path: Path::new("/v/a b.avi"),
            start: None,
            video: Some(0),
            audio: Some(1),
            encoder,
            quality: Quality::Source,
            source_height: Some(1080),
            hdr: false,
            burn: None,
        }
    }

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    /// The arguments between `-i <file>` and the audio options: what differs per encoder.
    fn video_part(args: &[String]) -> Vec<String> {
        let from = args.iter().position(|a| a == "-map").unwrap();
        let to = args.iter().position(|a| a == "-c:a").unwrap();
        args[from..to].to_vec()
    }

    #[test]
    fn fr16_software_transcode_is_x264_and_aac_in_fragmented_mp4() {
        assert_eq!(
            transcode_args(&job(Encoder::X264)),
            strings(&[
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
                "-i",
                "/v/a b.avi",
                "-map",
                "0:0",
                "-vf",
                "format=yuv420p",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-crf",
                "23",
                "-profile:v",
                "high",
                "-force_key_frames",
                "expr:gte(t,n_forced*1)",
                "-map",
                "0:1",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-ac",
                "2",
                "-sn",
                "-dn",
                "-movflags",
                "frag_keyframe+empty_moov+default_base_moof",
                "-f",
                "mp4",
                "pipe:1",
            ])
        );
    }

    #[test]
    fn fr16_each_encoder_has_its_own_arguments() {
        let table: [(Encoder, &[&str]); 6] = [
            (
                Encoder::VideoToolbox,
                &[
                    "-map",
                    "0:0",
                    "-vf",
                    "format=nv12",
                    "-c:v",
                    "h264_videotoolbox",
                    "-allow_sw",
                    "0",
                    "-realtime",
                    "1",
                    "-b:v",
                    "8000k",
                    "-profile:v",
                    "high",
                    "-force_key_frames",
                    "expr:gte(t,n_forced*1)",
                    "-map",
                    "0:1",
                ],
            ),
            (
                Encoder::Nvenc,
                &[
                    "-map",
                    "0:0",
                    "-vf",
                    "format=nv12",
                    "-c:v",
                    "h264_nvenc",
                    "-preset",
                    "p4",
                    "-b:v",
                    "8000k",
                    "-profile:v",
                    "high",
                    "-force_key_frames",
                    "expr:gte(t,n_forced*1)",
                    "-map",
                    "0:1",
                ],
            ),
            (
                Encoder::Qsv,
                &[
                    "-map",
                    "0:0",
                    "-vf",
                    "format=nv12",
                    "-c:v",
                    "h264_qsv",
                    "-preset",
                    "veryfast",
                    "-b:v",
                    "8000k",
                    "-profile:v",
                    "high",
                    "-force_key_frames",
                    "expr:gte(t,n_forced*1)",
                    "-map",
                    "0:1",
                ],
            ),
            (
                Encoder::Amf,
                &[
                    "-map",
                    "0:0",
                    "-vf",
                    "format=nv12",
                    "-c:v",
                    "h264_amf",
                    "-usage",
                    "transcoding",
                    "-quality",
                    "speed",
                    "-b:v",
                    "8000k",
                    "-profile:v",
                    "high",
                    "-force_key_frames",
                    "expr:gte(t,n_forced*1)",
                    "-map",
                    "0:1",
                ],
            ),
            (
                Encoder::Vaapi,
                &[
                    "-map",
                    "0:0",
                    "-vf",
                    "format=nv12,hwupload",
                    "-c:v",
                    "h264_vaapi",
                    "-b:v",
                    "8000k",
                    "-profile:v",
                    "high",
                    "-force_key_frames",
                    "expr:gte(t,n_forced*1)",
                    "-map",
                    "0:1",
                ],
            ),
            (
                Encoder::OpenH264,
                &[
                    "-map",
                    "0:0",
                    "-vf",
                    "format=yuv420p",
                    "-c:v",
                    "libopenh264",
                    "-b:v",
                    "8000k",
                    "-force_key_frames",
                    "expr:gte(t,n_forced*1)",
                    "-map",
                    "0:1",
                ],
            ),
        ];
        for (encoder, expected) in table {
            let args = transcode_args(&job(encoder));
            let from = args.iter().position(|a| a == "-map").unwrap();
            let to = args.iter().position(|a| a == "-c:a").unwrap();
            assert_eq!(args[from..to], strings(expected), "{encoder:?}");
        }
        // VA-API names its render node before the input.
        let vaapi = transcode_args(&job(Encoder::Vaapi));
        let device = vaapi.iter().position(|a| a == "-vaapi_device").unwrap();
        assert_eq!(vaapi[device + 1], "/dev/dri/renderD128");
        assert!(device < vaapi.iter().position(|a| a == "-i").unwrap());
    }

    #[test]
    fn fr16_encoder_preference_per_os() {
        use Encoder::{Amf, Nvenc, OpenH264, Qsv, Vaapi, VideoToolbox, X264};
        assert_eq!(preference(Os::MacOs), [VideoToolbox, X264, OpenH264]);
        assert_eq!(preference(Os::Windows), [Nvenc, Qsv, Amf, X264, OpenH264]);
        assert_eq!(preference(Os::Linux), [Nvenc, Vaapi, Qsv, X264, OpenH264]);
    }

    const ENCODERS: &str = "Encoders:\n V..... = Video\n A..... = Audio\n ------\n \
        V....D libx264              libx264 H.264\n V....D h264_nvenc           NVIDIA NVENC\n \
        V....D h264_qsv             Intel QSV\n V....D h264_vaapi           VA-API\n \
        V....D h264_videotoolbox    VideoToolbox\n A....D aac                  AAC\n";

    #[test]
    fn fr16_encoders_and_hwaccels_are_read_from_ffmpegs_lists() {
        let names = parse_encoders(ENCODERS);
        assert!(names.contains(&"libx264".to_owned()) && names.contains(&"aac".to_owned()));
        assert!(!names.contains(&"Video".to_owned()) && !names.contains(&"=".to_owned()));
        assert_eq!(
            parse_hwaccels("Hardware acceleration methods:\nvideotoolbox\ncuda\n"),
            ["videotoolbox", "cuda"]
        );
        let filters = parse_filters(
            "Filters:\n  T.. = Timeline\n  ------\n ... tonemap V->V x\n .S zscale V->V y\n",
        );
        assert_eq!(filters, ["tonemap", "zscale"]);
    }

    fn offered(hwaccels: &[&str]) -> Offered {
        Offered {
            encoders: parse_encoders(ENCODERS),
            hwaccels: strings(hwaccels),
            filters: strings(&["zscale", "tonemap"]),
        }
    }

    #[test]
    fn fr16_candidates_follow_the_os_and_what_ffmpeg_lists() {
        use Encoder::{Nvenc, Qsv, Vaapi, VideoToolbox, X264};
        let all = offered(&["videotoolbox", "cuda", "qsv", "vaapi"]);
        assert_eq!(all.candidates(Os::MacOs), [VideoToolbox, X264]);
        assert_eq!(all.candidates(Os::Windows), [Nvenc, Qsv, X264]);
        assert_eq!(all.candidates(Os::Linux), [Nvenc, Vaapi, Qsv, X264]);
        // A hardware encoder whose method isn't listed is left out; software stays.
        assert_eq!(offered(&["vaapi"]).candidates(Os::Linux), [Vaapi, X264]);
        assert_eq!(offered(&["x"]).candidates(Os::MacOs), [X264]);
        // Nothing listed at all: no encoder.
        assert!(Offered::default().candidates(Os::Linux).is_empty());
    }

    #[test]
    fn fr16_each_hardware_encoder_is_test_encoded_one_frame() {
        let got = check_args(Encoder::Nvenc);
        assert_eq!(
            got,
            strings(&[
                "-v",
                "error",
                "-nostdin",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=640x360:d=0.1",
                "-frames:v",
                "1",
                "-vf",
                "format=nv12",
                "-c:v",
                "h264_nvenc",
                "-f",
                "null",
                "-",
            ])
        );
        let vaapi = check_args(Encoder::Vaapi);
        assert!(
            vaapi
                .windows(2)
                .any(|w| w == ["-vaapi_device", "/dev/dri/renderD128"])
        );
        assert!(vaapi.contains(&"format=nv12,hwupload".to_owned()));
    }

    #[test]
    fn fr16_hdr_is_tone_mapped_to_sdr_before_the_frame_format() {
        let mut hdr = job(Encoder::X264);
        hdr.hdr = true;
        assert_eq!(
            video_filters(&hdr).join(","),
            "zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,\
             tonemap=tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p"
        );
        // Scaling runs first, while the picture is still small data.
        hdr.quality = Quality::P720;
        assert_eq!(video_filters(&hdr)[0], "scale=-2:720");
        assert!(video_filters(&hdr)[1].starts_with("zscale"));
        assert!(!Offered::default().tonemaps() && offered(&[]).tonemaps());
    }

    #[test]
    fn fr19_an_image_subtitle_is_burned_in_before_the_rest_of_the_chain() {
        let mut burned = job(Encoder::X264);
        burned.burn = Some(3);
        burned.quality = Quality::P1080;
        let args = transcode_args(&burned);
        let graph = args.iter().position(|a| a == "-filter_complex").unwrap();
        assert_eq!(
            args[graph + 1],
            "[0:0][0:3]overlay=eof_action=pass[burned];[burned]scale=-2:1080,format=yuv420p[v]"
        );
        assert_eq!(args[graph + 2..graph + 4], ["-map", "[v]"]);
        assert!(!args.contains(&"-vf".to_owned()));
    }

    #[test]
    fn nfr8_the_quality_ladder_steps_down_and_skips_what_would_not_shrink() {
        use Quality::{P720, P1080, Source};
        assert_eq!(Quality::first(Some(2160)), P1080);
        assert_eq!(Quality::first(Some(1080)), Source);
        assert_eq!(Quality::first(None), Source);
        assert_eq!(Source.lower(Some(1080)), Some(P720));
        assert_eq!(Source.lower(None), Some(P1080));
        assert_eq!(P1080.lower(Some(2160)), Some(P720));
        assert_eq!(Source.lower(Some(720)), None);
        assert_eq!(Source.lower(Some(480)), None);
        assert_eq!(P720.lower(Some(2160)), None);
        assert_eq!(
            ["source", "1080p", "720p"],
            [Source, P1080, P720].map(Quality::as_str)
        );
    }

    #[test]
    fn nfr8_lower_qualities_scale_and_set_the_bitrate() {
        let mut slow = job(Encoder::Nvenc);
        slow.quality = Quality::P720;
        let args = video_part(&transcode_args(&slow));
        assert!(
            args.windows(2)
                .any(|w| w == ["-vf", "scale=-2:720,format=nv12"])
        );
        assert!(args.windows(2).any(|w| w == ["-b:v", "5000k"]));
        slow.source_height = Some(2160);
        slow.quality = Quality::Source;
        assert!(
            video_part(&transcode_args(&slow))
                .windows(2)
                .any(|w| w == ["-b:v", "20000k"])
        );
    }

    #[test]
    fn fr16_a_transcode_seeks_before_the_input_and_audio_only_has_no_video() {
        let mut seek = job(Encoder::X264);
        seek.start = Some(61.25);
        let args = transcode_args(&seek);
        let (ss, input) = (
            args.iter().position(|a| a == "-ss").unwrap(),
            args.iter().position(|a| a == "-i").unwrap(),
        );
        assert_eq!(args[ss + 1], "61.250");
        assert!(ss < input);
        let mut audio = job(Encoder::X264);
        audio.video = None;
        let args = transcode_args(&audio);
        assert!(args.contains(&"-vn".to_owned()) && !args.contains(&"libx264".to_owned()));
        assert!(args.windows(2).any(|w| w == ["-c:a", "aac"]));
    }

    #[test]
    fn nfr8_progress_lines_are_told_from_errors() {
        assert_eq!(
            parse_progress("speed=1.52x"),
            Some(ProgressLine::Speed(Some(1.52)))
        );
        assert_eq!(
            parse_progress("speed= N/A"),
            Some(ProgressLine::Speed(None))
        );
        assert_eq!(
            parse_progress("out_time_us=2500000"),
            Some(ProgressLine::Time(2.5))
        );
        assert_eq!(parse_progress("out_time_us=N/A"), Some(ProgressLine::Other));
        assert_eq!(
            parse_progress("progress=continue"),
            Some(ProgressLine::BlockEnd)
        );
        assert_eq!(parse_progress("fps=24.0"), Some(ProgressLine::Other));
        assert_eq!(
            parse_progress("stream_0_0_q=-1.0"),
            Some(ProgressLine::Other)
        );
        assert_eq!(parse_progress("[h264 @ 0x1] error while decoding"), None);
        assert_eq!(parse_progress("Conversion failed!"), None);
    }

    fn block(monitor: &mut Monitor, time: f64, speed: f64) -> bool {
        monitor.feed(ProgressLine::Time(time));
        monitor.feed(ProgressLine::Speed(Some(speed)));
        monitor.feed(ProgressLine::BlockEnd)
    }

    #[test]
    fn nfr8_a_run_that_stays_slow_after_warm_up_is_too_slow() {
        let mut monitor = Monitor::default();
        // Slow while starting up: nobody is judged yet.
        for n in 0..6 {
            assert!(!block(&mut monitor, f64::from(n) * 0.5, 0.2));
        }
        let verdicts: Vec<bool> = (0..4)
            .map(|n| block(&mut monitor, 5.0 + f64::from(n), 0.8))
            .collect();
        assert_eq!(verdicts, [false, false, false, true]);
    }

    #[test]
    fn nfr8_one_slow_block_or_a_fast_run_is_fine() {
        let mut monitor = Monitor::default();
        for n in 0..10 {
            let speed = if n == 5 { 0.5 } else { 1.6 };
            assert!(!block(&mut monitor, 6.0 + f64::from(n), speed));
        }
        // N/A speed counts as nothing.
        monitor.feed(ProgressLine::Time(30.0));
        monitor.feed(ProgressLine::Speed(None));
        assert!(!monitor.feed(ProgressLine::BlockEnd));
    }
}
