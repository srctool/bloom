// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `bloom.play` for a live transcode (FR-16, NFR-7, NFR-8): the encoder the sidecar picks, the
//! arguments FFmpeg gets, the step down the quality ladder when `-progress` says the machine is
//! too slow, and a real x264/AAC conversion. The host scripts what FFmpeg lists and prints;
//! hardware encoders can't be run here (Q10), only chosen and given their arguments.

#![allow(clippy::unwrap_used)]

mod common;

use std::time::{Duration, Instant};

use bloom_core::play::transcode::{Encoder, Offered, Os, parse_encoders, preference};
use bloom_sidecar::Config;
use common::{Host, Script, ready};
use serde_json::{Value, json};

const STATE: &str = "srctool.bloom.play.state";

fn assert_matches(definition: &str, value: &Value) {
    let mut schema: Value =
        serde_json::from_str(include_str!("../../../protocol/schema/bloom.json")).unwrap();
    schema["$ref"] = json!(format!("#/definitions/{definition}"));
    let validator = jsonschema::validator_for(&schema).unwrap();
    let errors: Vec<String> = validator
        .iter_errors(value)
        .map(|e| e.to_string())
        .collect();
    assert!(errors.is_empty(), "{definition}: {errors:?} in {value}");
}

fn probe_json(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../bloom-core/tests/probe/{name}.json"));
    std::fs::read_to_string(path).unwrap()
}

/// WebKit on macOS: H.264 and AAC in MP4, nothing else.
fn webkit() -> Value {
    json!({
        "mime": ["video/mp4; codecs=\"avc1.640028\"", "video/mp4; codecs=\"mp4a.40.2\""],
        "mse": ["video/mp4; codecs=\"avc1.640028\"", "video/mp4; codecs=\"mp4a.40.2\"",
                "audio/mp4; codecs=\"mp4a.40.2\""],
    })
}

struct Opened {
    host: Host,
    id: Value,
    dir: tempfile::TempDir,
}

async fn opened(name: &str, probe: String) -> Opened {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(name), b"x").unwrap();
    open_dir(dir, probe).await
}

async fn open_dir(dir: tempfile::TempDir, probe: String) -> Opened {
    let mut host = ready(Config {
        project: Some(dir.path().to_path_buf()),
    })
    .await;
    host.ffprobe = Some(probe);
    let opened = host
        .execute("bloom.open", json!({ "root": "" }))
        .await
        .outcome
        .unwrap();
    let index = opened["indexId"].clone();
    host.wait_for(|p| p["indexId"] == index && p["done"] == json!(true))
        .await;
    let page = host
        .execute(
            "bloom.items",
            json!({ "indexId": index, "from": 0, "count": 10 }),
        )
        .await
        .outcome
        .unwrap();
    let id = page["items"][0]["id"].clone();
    Opened { host, id, dir }
}

async fn play(open: &mut Opened) -> Response {
    let params = json!({ "id": open.id, "caps": webkit() });
    open.host.execute("bloom.play", params).await
}

type Response = croft_protocol::Response;

async fn played(open: &mut Opened) -> Value {
    play(open).await.outcome.unwrap()
}

fn states(host: &Host, play_id: &str) -> Vec<Value> {
    host.events
        .iter()
        .filter(|(topic, payload)| topic == STATE && payload["playId"] == json!(play_id))
        .map(|(_, payload)| payload.clone())
        .collect()
}

/// `(state, quality)` of every state a play published.
fn story(host: &Host, play_id: &str) -> Vec<(String, Option<String>)> {
    states(host, play_id)
        .iter()
        .map(|payload| {
            (
                payload["state"].as_str().unwrap().to_owned(),
                payload["quality"].as_str().map(str::to_owned),
            )
        })
        .collect()
}

fn script(chunks: &[&[u8]], exit: Option<i64>) -> Script {
    Script {
        chunks: chunks.iter().map(|chunk| chunk.to_vec()).collect(),
        exit,
        ..Script::default()
    }
}

/// The arguments of every conversion FFmpeg was started for (not the listings and test encodes).
fn conversions(host: &Host) -> Vec<Vec<String>> {
    host.spawned
        .iter()
        .filter(|(command, args)| command == "ffmpeg" && args.iter().any(|a| a == "-progress"))
        .map(|(_, args)| args.clone())
        .collect()
}

/// Every other time FFmpeg was started: what it was asked to list or test.
fn asked(host: &Host) -> Vec<Vec<String>> {
    host.spawned
        .iter()
        .filter(|(command, args)| command == "ffmpeg" && !args.iter().any(|a| a == "-progress"))
        .map(|(_, args)| args.clone())
        .collect()
}

fn value_after<'a>(args: &'a [String], flag: &str) -> &'a str {
    let at = args.iter().position(|arg| arg == flag).unwrap();
    &args[at + 1]
}

/// Four half-second blocks, each past warm-up and at half speed.
fn slow_progress() -> String {
    "out_time_us=7000000\nspeed=0.5x\nprogress=continue\n".repeat(4)
}

fn slow() -> Script {
    Script {
        chunks: vec![b"fragment".to_vec()],
        stderr: slow_progress(),
        exit: None,
    }
}

#[tokio::test]
async fn fr16_a_transcode_runs_x264_and_aac_into_a_stream_when_no_hardware_works() {
    let mut open = opened("a.avi", probe_json("avi_mpeg4")).await;
    open.host.ffmpeg.push_back(Script {
        chunks: vec![b"\0\0\0\x18ftypiso5".to_vec(), b"moof".to_vec()],
        stderr: "out_time_us=1000000\nspeed=1.6x\nprogress=end\n".into(),
        exit: Some(0),
    });
    let played = played(&mut open).await;
    assert_matches("PlayResult", &played);
    assert_eq!(played["plan"], json!("transcode"));
    let (stream, play_id) = (
        played["streamId"].as_str().unwrap().to_owned(),
        played["playId"].as_str().unwrap().to_owned(),
    );
    open.host
        .wait_for(|p| p["playId"] == json!(play_id) && p["state"] == json!("ended"))
        .await;
    assert_eq!(open.host.streams[&stream], b"\0\0\0\x18ftypiso5moof");
    assert!(open.host.closed.contains(&stream));
    let quality = Some("source".to_owned());
    assert_eq!(
        story(&open.host, &play_id),
        [
            ("starting".to_owned(), quality.clone()),
            ("playing".to_owned(), quality.clone()),
            ("ended".to_owned(), quality),
        ]
    );
    for payload in states(&open.host, &play_id) {
        assert_matches("PlayState", &payload);
    }
    let all = conversions(&open.host);
    assert_eq!(all.len(), 1);
    let args = &all[0];
    assert_eq!(value_after(args, "-c:v"), "libx264");
    assert_eq!(value_after(args, "-c:a"), "aac");
    // 640x480 AVI: no scale, no tone map.
    assert_eq!(value_after(args, "-vf"), "format=yuv420p");
    assert!(
        open.dir
            .path()
            .join("a.avi")
            .to_string_lossy()
            .eq(value_after(args, "-i"))
    );
}

#[tokio::test]
async fn fr16_the_first_hardware_encoder_that_really_works_is_chosen() {
    let os = Os::current();
    let offered = Offered {
        encoders: parse_encoders(common::ENCODERS),
        hwaccels: Vec::new(),
        filters: Vec::new(),
    };
    let hardware: Vec<Encoder> = offered
        .candidates(os)
        .into_iter()
        .filter(|e| e.hardware())
        .collect();
    assert!(!hardware.is_empty(), "{os:?} has hardware encoders to try");
    for (works, expect) in [
        // The last hardware encoder works; those before it are tried and fail.
        (
            hardware.last().unwrap().name(),
            hardware.last().unwrap().name(),
        ),
        ("none", "libx264"),
    ] {
        let mut open = opened("a.avi", probe_json("avi_mpeg4")).await;
        open.host.hardware_works = vec![works.to_owned()];
        open.host.ffmpeg.push_back(script(&[b"x"], Some(0)));
        played(&mut open).await;
        assert_eq!(value_after(&conversions(&open.host)[0], "-c:v"), expect);
        // Each hardware candidate up to the one that works got a one-frame test encode.
        let tried: Vec<String> = asked(&open.host)
            .iter()
            .filter(|args| args.iter().any(|a| a == "-frames:v"))
            .map(|args| value_after(args, "-c:v").to_owned())
            .collect();
        let expected: Vec<&str> = hardware
            .iter()
            .map(|e| e.name())
            .take_while(|name| *name != works)
            .chain(hardware.iter().map(|e| e.name()).filter(|n| *n == works))
            .collect();
        assert_eq!(tried, expected, "{os:?}");
    }
    // The order is the OS's preference.
    assert!(preference(os)[0].hardware());
}

#[tokio::test]
async fn fr16_an_ffmpeg_with_no_h264_encoder_says_so() {
    let mut open = opened("a.avi", probe_json("avi_mpeg4")).await;
    open.host.encoders = "Encoders:\n ------\n A....D aac x\n".into();
    let response = play(&mut open).await;
    let error = serde_json::to_value(response.outcome.unwrap_err()).unwrap();
    assert_eq!(error["code"], json!(-32014));
    assert!(conversions(&open.host).is_empty());
    assert!(open.host.streams.is_empty() || open.host.closed.len() == open.host.streams.len());
}

#[tokio::test]
async fn fr16_hdr_is_tone_mapped_when_ffmpeg_has_the_filters_and_not_when_it_hasnt() {
    for (filters, mapped) in [
        (
            "Filters:\n ------\n ... tonemap V->V x\n .S. zscale V->V y\n",
            true,
        ),
        ("Filters:\n ------\n ... tonemap V->V x\n", false),
    ] {
        let mut open = opened("a.mkv", probe_json("mkv_hevc_main10_hdr")).await;
        open.host.filters = filters.into();
        open.host.ffmpeg.push_back(script(&[b"x"], Some(0)));
        let played = played(&mut open).await;
        assert_eq!(played["plan"], json!("transcode"));
        let chain = value_after(&conversions(&open.host)[0], "-vf").to_owned();
        // 2160 lines start at 1080p.
        assert!(chain.starts_with("scale=-2:1080"), "{chain}");
        assert_eq!(chain.contains("tonemap=tonemap=hable"), mapped, "{chain}");
    }
}

#[tokio::test]
async fn nfr8_a_slow_transcode_steps_down_to_720p_then_fails_as_too_slow() {
    let mut open = opened("a.mkv", probe_json("mkv_hevc_main10_hdr")).await;
    open.host.ffmpeg.push_back(slow());
    open.host.ffmpeg.push_back(slow());
    let played = played(&mut open).await;
    let (play_id, first) = (
        played["playId"].as_str().unwrap().to_owned(),
        played["streamId"].as_str().unwrap().to_owned(),
    );
    // 1080p is too slow: the viewer is told, the stream ends, the first FFmpeg is killed.
    open.host
        .wait_for(|p| {
            p["playId"] == json!(play_id)
                && p["state"] == json!("starting")
                && p["quality"] == json!("720p")
        })
        .await;
    open.host
        .wait_until(|host| {
            host.closed.contains(&first) && host.log.iter().any(|l| l.starts_with("kill "))
        })
        .await;

    // The viewer asks for where it is; the next FFmpeg starts at the lower quality.
    let seeked = open
        .host
        .execute("bloom.play.seek", json!({ "playId": play_id, "at": 12.5 }))
        .await
        .outcome
        .unwrap();
    let second = seeked["streamId"].as_str().unwrap().to_owned();
    assert_ne!(first, second);
    let all = conversions(&open.host);
    assert_eq!(all.len(), 2);
    assert!(value_after(&all[0], "-vf").starts_with("scale=-2:1080"));
    assert!(value_after(&all[1], "-vf").starts_with("scale=-2:720"));
    assert_eq!(value_after(&all[1], "-ss"), "12.500");

    // And 720p is too slow as well: nothing lower to try.
    open.host
        .wait_for(|p| p["playId"] == json!(play_id) && p["state"] == json!("failed"))
        .await;
    let last = states(&open.host, &play_id).pop().unwrap();
    assert_matches("PlayState", &last);
    assert_eq!(last["quality"], json!("720p"));
    assert_eq!(last["error"]["code"], json!("bloom-transcode-too-slow"));
    open.host
        .wait_until(|host| host.closed.contains(&second))
        .await;
    let story = story(&open.host, &play_id);
    let qualities: Vec<&str> = story.iter().filter_map(|(_, q)| q.as_deref()).collect();
    assert_eq!(qualities[0], "1080p");
    assert_eq!(*qualities.last().unwrap(), "720p");
}

#[tokio::test]
async fn nfr8_a_fast_transcode_and_slow_warm_up_do_not_step_down() {
    let mut open = opened("a.avi", probe_json("avi_mpeg4")).await;
    // Slow, but inside the warm-up: never judged.
    let early = "out_time_us=2000000\nspeed=0.3x\nprogress=continue\n".repeat(8);
    open.host.ffmpeg.push_back(Script {
        chunks: vec![b"x".to_vec()],
        stderr: early,
        exit: Some(0),
    });
    let played = played(&mut open).await;
    let play_id = played["playId"].as_str().unwrap().to_owned();
    open.host
        .wait_for(|p| p["playId"] == json!(play_id) && p["state"] == json!("ended"))
        .await;
    assert!(
        story(&open.host, &play_id)
            .iter()
            .all(|(_, quality)| quality.as_deref() == Some("source"))
    );
}

#[tokio::test]
async fn fr16_a_failed_transcode_reports_ffmpegs_errors_without_the_progress() {
    let mut open = opened("a.avi", probe_json("avi_mpeg4")).await;
    open.host.ffmpeg.push_back(Script {
        chunks: Vec::new(),
        stderr:
            "frame=1\nspeed=1x\nprogress=continue\nUnknown encoder 'libx264'\nConversion failed!\n"
                .into(),
        exit: Some(1),
    });
    let played = played(&mut open).await;
    let play_id = played["playId"].as_str().unwrap().to_owned();
    open.host
        .wait_for(|p| p["playId"] == json!(play_id) && p["state"] == json!("failed"))
        .await;
    let last = states(&open.host, &play_id).pop().unwrap();
    assert_matches("PlayState", &last);
    assert_eq!(last["error"]["code"], json!("bloom-ffmpeg-failed"));
    assert_eq!(
        last["error"]["message"],
        json!("Unknown encoder 'libx264'\nConversion failed!")
    );
}

#[tokio::test]
async fn fr16_an_audio_file_is_converted_to_aac_without_looking_for_a_video_encoder() {
    let mut open = opened("a.wma", probe_json("wma")).await;
    open.host.ffmpeg.push_back(script(&[b"x"], Some(0)));
    let played = played(&mut open).await;
    assert_eq!(played["plan"], json!("transcode"));
    assert_eq!(played["mime"], json!("audio/mp4; codecs=\"mp4a.40.2\""));
    let all = conversions(&open.host);
    assert!(all[0].iter().any(|a| a == "-vn"));
    assert!(!all[0].iter().any(|a| a == "-c:v"));
    assert!(asked(&open.host).is_empty(), "no listings for sound");
}

fn have_ffmpeg() -> bool {
    ["ffmpeg", "ffprobe"].iter().all(|program| {
        std::process::Command::new(program)
            .arg("-version")
            .output()
            .is_ok_and(|out| out.status.success())
    }) && std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()
        .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains("libx264"))
}

/// A 12 s 1080p MPEG-4 Part 2 file in AVI (nothing plays that in a webview) made with FFmpeg.
fn generate_avi(path: &std::path::Path) {
    let made = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=1920x1080:rate=30")
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
        .args(["-t", "12", "-c:v", "mpeg4", "-q:v", "3", "-c:a", "aac"])
        .arg(path)
        .status();
    assert!(
        made.is_ok_and(|status| status.success()),
        "ffmpeg makes the file"
    );
}

#[tokio::test]
async fn nfr7_real_ffmpeg_transcodes_an_avi_to_x264_aac_with_a_first_picture_fast_and_seeks() {
    if !have_ffmpeg() {
        eprintln!("skipped: ffmpeg, ffprobe and libx264 aren't available (they always run in CI)");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    generate_avi(&dir.path().join("clip.avi"));
    let probe = std::process::Command::new("ffprobe")
        .args(bloom_core::play::probe_args(&dir.path().join("clip.avi")))
        .output()
        .unwrap();
    assert!(probe.status.success());
    let mut open = open_dir(dir, String::from_utf8(probe.stdout).unwrap()).await;
    open.host.real_ffmpeg = true;

    let began = Instant::now();
    let played = played(&mut open).await;
    assert_eq!(played["plan"], json!("transcode"));
    let stream = played["streamId"].as_str().unwrap().to_owned();
    // The first picture is the first fragment: ftyp and moov come first, then a `moof`.
    open.host
        .wait_until(|host| {
            host.streams
                .get(&stream)
                .is_some_and(|b| b.windows(4).any(|w| w == b"moof"))
        })
        .await;
    let first = began.elapsed();
    assert_eq!(&open.host.streams[&stream][4..8], b"ftyp");

    let began = Instant::now();
    let seeked = open
        .host
        .execute(
            "bloom.play.seek",
            json!({ "playId": played["playId"], "at": 6 }),
        )
        .await
        .outcome
        .unwrap();
    let second = seeked["streamId"].as_str().unwrap().to_owned();
    open.host
        .wait_until(|host| {
            host.streams
                .get(&second)
                .is_some_and(|b| b.windows(4).any(|w| w == b"moof"))
        })
        .await;
    let seek = began.elapsed();
    eprintln!("MEASURED first picture {first:?}, seek {seek:?}");
    assert!(
        first < Duration::from_secs(2),
        "NFR-7: first picture {first:?}"
    );
    assert!(seek < Duration::from_millis(1500), "seek {seek:?}");
    open.host
        .wait_for(|p| {
            p["playId"] == played["playId"] && matches!(p["state"].as_str(), Some("ended"))
        })
        .await;
    let all = states(&open.host, played["playId"].as_str().unwrap());
    assert!(
        all.iter().all(|s| s["state"] != json!("failed")),
        "no failure: {all:?}"
    );
}
