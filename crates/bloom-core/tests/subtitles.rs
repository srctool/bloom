// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! FR-19: text subtitles become WebVTT; the tracks a viewer picks reach the plan and FFmpeg.

#![allow(clippy::unwrap_used)]

use std::path::Path;

use bloom_core::play::subtitles::{Source, ass_to_vtt, extract_args, source_of, srt_to_vtt};
use bloom_core::play::transcode::{Encoder, Quality, Transcode, transcode_args};
use bloom_core::play::{Caps, Choice, Plan, Probe, Remux, parse, plan_with, remux_args};

#[test]
fn fr19_srt_timing_becomes_webvtt_timing() {
    let vtt = srt_to_vtt(
        "1\n00:00:01,500 --> 00:00:03,250\nHello\n\n2\n01:02:03,4 --> 01:02:04,000\nBye\n",
    );
    assert_eq!(
        vtt,
        "WEBVTT\n\n00:00:01.500 --> 00:00:03.250\nHello\n\n01:02:03.400 --> 01:02:04.000\nBye\n\n"
    );
}

#[test]
fn fr19_srt_with_a_bom_windows_line_ends_and_no_cue_numbers_is_read() {
    let vtt = srt_to_vtt(
        "\u{feff}00:00:01,000 --> 00:00:02,000\r\nOne\r\nTwo\r\n\r\n3\r\n00:00:03,000 --> 00:00:04,000 X1:100\r\nThree\r\n",
    );
    assert_eq!(
        vtt,
        "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nOne\nTwo\n\n00:00:03.000 --> 00:00:04.000\nThree\n\n"
    );
}

#[test]
fn fr19_srt_text_is_escaped_and_only_basic_tags_stay() {
    let table = [
        ("Tom & Jerry", "Tom &amp; Jerry"),
        ("I <3 you", "I &lt;3 you"),
        ("a < b", "a &lt; b"),
        (
            "<i>slanted</i> and <b>bold</b> <u>under</u>",
            "<i>slanted</i> and <b>bold</b> <u>under</u>",
        ),
        ("<font color=\"red\">red</font>", "red"),
        ("{\\an8}top", "top"),
        ("<I>upper</I>", "<i>upper</i>"),
        ("x --> y", "x --&gt; y"),
    ];
    for (given, want) in table {
        let vtt = srt_to_vtt(&format!("1\n00:00:01,000 --> 00:00:02,000\n{given}\n"));
        assert!(
            vtt.ends_with(&format!("{want}\n\n")),
            "{given:?} gave {vtt:?}"
        );
    }
}

#[test]
fn fr19_empty_and_broken_srt_cues_are_dropped() {
    let vtt = srt_to_vtt(
        "1\n00:00:01,000 --> 00:00:02,000\n\n\n2\nnot a time --> nope\ntext\n\n3\n00:00:05,000 --> 00:00:06,000\nkept\n",
    );
    assert_eq!(vtt, "WEBVTT\n\n00:00:05.000 --> 00:00:06.000\nkept\n\n");
}

const ASS: &str = "[Script Info]\nTitle: x\n\n[V4+ Styles]\nFormat: Name, Fontname\nStyle: Default,Arial\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.50,0:00:03.00,Default,,0,0,0,,{\\an8\\i1}Top, with comma\\Nsecond line\nComment: 0,0:00:04.00,0:00:05.00,Default,,0,0,0,,not shown\nDialogue: 0,0:00:06.00,0:00:07.00,Default,,0,0,0,,{\\pos(1,2)}\nDialogue: 1,1:02:03.25,1:02:04.00,Default,,0,0,0,,A\\hB & <C>\n";

#[test]
fn fr19_ass_styling_is_stripped_and_dialogue_becomes_cues() {
    assert_eq!(
        ass_to_vtt(ASS),
        "WEBVTT\n\n00:00:01.500 --> 00:00:03.000\nTop, with comma\nsecond line\n\n01:02:03.250 --> 01:02:04.000\nA B &amp; &lt;C&gt;\n\n"
    );
}

#[test]
fn fr19_ass_without_a_format_line_uses_the_standard_columns() {
    let ass = "[Events]\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,Hi\n";
    assert_eq!(
        ass_to_vtt(ass),
        "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nHi\n\n"
    );
}

#[test]
fn fr19_each_text_codec_is_read_as_srt_or_ass_and_pictures_are_not_text() {
    for codec in ["subrip", "srt", "mov_text", "webvtt", "text"] {
        assert_eq!(source_of(codec), Some(Source::Srt), "{codec}");
    }
    for codec in ["ass", "ssa"] {
        assert_eq!(source_of(codec), Some(Source::Ass), "{codec}");
    }
    for codec in ["hdmv_pgs_subtitle", "dvd_subtitle", "dvb_subtitle", "mjpeg"] {
        assert_eq!(source_of(codec), None, "{codec}");
    }
}

#[test]
fn fr19_extracting_a_track_maps_that_stream_to_stdout() {
    let args = extract_args(Path::new("/m/a.mkv"), 3, Source::Srt);
    assert_eq!(
        args,
        [
            "-v", "error", "-nostdin", "-i", "/m/a.mkv", "-map", "0:3", "-f", "srt", "pipe:1"
        ]
    );
    assert!(
        extract_args(Path::new("/m/a.mkv"), 7, Source::Ass).ends_with(&[
            "0:7".to_owned(),
            "-f".to_owned(),
            "ass".to_owned(),
            "pipe:1".to_owned()
        ])
    );
}

fn two_audio() -> Probe {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/probe/mkv_h264_two_audio_srt.json");
    parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn caps(mime: &[&str], mse: &[&str]) -> Caps {
    Caps {
        mime: mime.iter().map(|entry| (*entry).to_owned()).collect(),
        mse: mse.iter().map(|entry| (*entry).to_owned()).collect(),
    }
}

/// A webview that plays Matroska by itself (WebView2) and takes MP4 fragments.
fn mkv_player() -> Caps {
    caps(
        &[
            "video/x-matroska; codecs=\"avc1.640028\"",
            "video/x-matroska; codecs=\"mp4a.40.2\"",
        ],
        &[
            "video/mp4; codecs=\"avc1.640028\"",
            "video/mp4; codecs=\"mp4a.40.2\"",
        ],
    )
}

#[test]
fn fr19_the_files_own_default_audio_keeps_the_direct_plan() {
    let probe = two_audio();
    let plain = plan_with(&probe, &mkv_player(), &Choice::default()).unwrap();
    assert_eq!(plain.plan, Plan::Direct);
    let default = plan_with(
        &probe,
        &mkv_player(),
        &Choice {
            audio: Some(1),
            subtitle: Some(3),
        },
    )
    .unwrap();
    assert_eq!(
        default.plan,
        Plan::Direct,
        "the default audio and a text subtitle need no conversion"
    );
}

#[test]
fn fr19_another_audio_track_cannot_be_played_directly_so_it_is_remuxed() {
    let probe = two_audio();
    let chosen = plan_with(
        &probe,
        &mkv_player(),
        &Choice {
            audio: Some(2),
            subtitle: None,
        },
    )
    .unwrap();
    assert_eq!(chosen.plan, Plan::Remux);
    assert!(chosen.mime.contains("mp4a.40.2"), "{}", chosen.mime);
}

#[test]
fn fr19_a_picture_subtitle_forces_a_transcode_that_burns_it_in() {
    let probe = two_audio();
    let choice = Choice {
        audio: None,
        subtitle: Some(4),
    };
    assert_eq!(probe.burn(&choice), Some(4));
    assert_eq!(
        plan_with(&probe, &mkv_player(), &choice).unwrap().plan,
        Plan::Transcode
    );
    // A text track is drawn by the viewer, never burned.
    assert_eq!(
        probe.burn(&Choice {
            audio: None,
            subtitle: Some(3)
        }),
        None
    );
    // A stream that isn't a subtitle, or isn't there, burns nothing.
    assert_eq!(
        probe.burn(&Choice {
            audio: None,
            subtitle: Some(1)
        }),
        None
    );
    assert_eq!(
        probe.burn(&Choice {
            audio: None,
            subtitle: Some(99)
        }),
        None
    );
}

#[test]
fn fr19_an_audio_index_that_isnt_an_audio_stream_changes_nothing() {
    let probe = two_audio();
    let chosen = plan_with(
        &probe,
        &mkv_player(),
        &Choice {
            audio: Some(3),
            subtitle: None,
        },
    )
    .unwrap();
    assert_eq!(chosen.plan, Plan::Direct);
}

#[test]
fn fr19_switching_audio_restarts_ffmpeg_with_that_streams_map() {
    let path = Path::new("/m/a.mkv");
    let args = |audio| {
        remux_args(&Remux {
            path,
            start: Some(12.0),
            video: 0,
            audio: Some(audio),
        })
    };
    let maps = |args: &[String]| {
        args.windows(2)
            .filter(|pair| pair[0] == "-map")
            .map(|pair| pair[1].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(maps(&args(1)), ["0:0", "0:1"]);
    assert_eq!(maps(&args(2)), ["0:0", "0:2"]);

    let job = |audio| Transcode {
        path,
        start: Some(12.0),
        video: Some(0),
        audio: Some(audio),
        encoder: Encoder::X264,
        quality: Quality::Source,
        source_height: Some(1080),
        hdr: false,
        burn: None,
    };
    let transcoded = transcode_args(&job(2));
    assert_eq!(maps(&transcoded), ["0:0", "0:2"]);
}

#[test]
fn fr19_a_picture_subtitle_is_drawn_over_the_chosen_video_before_encoding() {
    let job = Transcode {
        path: Path::new("/m/a.mkv"),
        start: None,
        video: Some(0),
        audio: Some(2),
        encoder: Encoder::X264,
        quality: Quality::Source,
        source_height: Some(1080),
        hdr: false,
        burn: Some(4),
    };
    let args = transcode_args(&job);
    let at = args
        .iter()
        .position(|arg| arg == "-filter_complex")
        .unwrap();
    assert!(
        args[at + 1].starts_with("[0:0][0:4]overlay=eof_action=pass[burned];"),
        "{}",
        args[at + 1]
    );
    assert!(args.windows(2).any(|pair| pair == ["-map", "0:2"]));
    assert!(args.windows(2).any(|pair| pair == ["-map", "[v]"]));
}
