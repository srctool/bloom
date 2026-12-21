// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `bloom.play` for a remux, `bloom.play.seek` and `bloom.play.stop` (FR-16, NFR-7): FFmpeg is
//! started through the host's `process` API with `-c copy` into fragmented MP4 on stdout, which
//! the sidecar writes to a host stream. The host here scripts what FFmpeg prints; the last test
//! runs the real one and skips when it isn't installed.

#![allow(clippy::unwrap_used)]

mod common;

use std::time::{Duration, Instant};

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

/// WebKit on macOS: MP4 with H.264 and AAC, no Matroska.
fn webkit() -> Value {
    json!({
        "mime": ["video/mp4; codecs=\"avc1.640028\"", "video/mp4; codecs=\"mp4a.40.2\""],
        "mse": ["video/mp4; codecs=\"avc1.640028\"", "video/mp4; codecs=\"mp4a.40.2\""],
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

async fn play(open: &mut Opened) -> Value {
    let params = json!({ "id": open.id, "caps": webkit() });
    open.host
        .execute("bloom.play", params)
        .await
        .outcome
        .unwrap()
}

fn states(host: &Host, play_id: &str) -> Vec<Value> {
    host.events
        .iter()
        .filter(|(topic, payload)| topic == STATE && payload["playId"] == json!(play_id))
        .map(|(_, payload)| payload.clone())
        .collect()
}

fn names(host: &Host, play_id: &str) -> Vec<String> {
    states(host, play_id)
        .iter()
        .map(|payload| payload["state"].as_str().unwrap().to_owned())
        .collect()
}

fn script(chunks: &[&[u8]], exit: Option<i64>) -> Script {
    Script {
        chunks: chunks.iter().map(|chunk| chunk.to_vec()).collect(),
        exit,
        ..Script::default()
    }
}

fn ffmpeg_calls(host: &Host) -> Vec<&Vec<String>> {
    host.spawned
        .iter()
        .filter(|(command, _)| command == "ffmpeg")
        .map(|(_, args)| args)
        .collect()
}

#[tokio::test]
async fn fr16_a_remux_starts_ffmpeg_with_copy_into_fragmented_mp4_and_answers_with_a_stream() {
    let mut open = opened("a.mkv", probe_json("mkv_h264_aac")).await;
    open.host
        .ffmpeg
        .push_back(script(&[b"\0\0\0\x18ftypiso5", b"moof", b"mdat"], Some(0)));
    let played = play(&mut open).await;
    assert_matches("PlayResult", &played);
    assert_eq!(played["plan"], json!("remux"));
    assert!(played.get("url").is_none());
    let stream = played["streamId"].as_str().unwrap().to_owned();
    let play_id = played["playId"].as_str().unwrap().to_owned();

    open.host
        .wait_for(|p| p["playId"] == json!(play_id) && p["state"] == json!("ended"))
        .await;
    // The bytes arrive in the order FFmpeg printed them.
    assert_eq!(open.host.streams[&stream], b"\0\0\0\x18ftypiso5moofmdat");
    assert!(open.host.closed.contains(&stream));
    assert_eq!(
        names(&open.host, &play_id),
        ["starting", "playing", "ended"]
    );
    for payload in states(&open.host, &play_id) {
        assert_matches("PlayState", &payload);
    }
    // Streams 0 (video) and 1 (audio) of the fixture, copied, no start time.
    let path = open.dir.path().join("a.mkv").to_string_lossy().into_owned();
    assert_eq!(
        ffmpeg_calls(&open.host)[0],
        &[
            "-v",
            "error",
            "-nostdin",
            "-i",
            &path,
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
        ]
    );
}

#[tokio::test]
async fn fr16_a_seek_kills_the_first_ffmpeg_before_the_second_starts() {
    let mut open = opened("a.mkv", probe_json("mkv_h264_aac")).await;
    open.host.ffmpeg.push_back(script(&[b"first"], None));
    open.host.ffmpeg.push_back(script(&[b"second"], Some(0)));
    let played = play(&mut open).await;
    let (play_id, first) = (
        played["playId"].as_str().unwrap().to_owned(),
        played["streamId"].as_str().unwrap().to_owned(),
    );
    open.host
        .wait_for(|p| p["playId"] == json!(play_id) && p["state"] == json!("playing"))
        .await;

    let params = json!({ "playId": play_id, "at": 61.25 });
    assert_matches("SeekParams", &params);
    let seeked = open
        .host
        .execute("bloom.play.seek", params)
        .await
        .outcome
        .unwrap();
    assert_matches("SeekResult", &seeked);
    let second = seeked["streamId"].as_str().unwrap().to_owned();
    assert_ne!(first, second);

    open.host
        .wait_until(|host| host.streams.get(&second).is_some_and(|b| b == b"second"))
        .await;
    // spawn pr2 is the first ffmpeg (pr1 was ffprobe); the kill and the first stream's close come
    // before the second ffmpeg and its stream are made.
    let log = open.host.log.clone();
    let place = |entry: &str| log.iter().position(|line| line == entry).unwrap();
    assert!(place("kill pr2") < place("spawn pr3"), "{log:?}");
    assert!(
        place(&format!("close {first}")) < place("spawn pr3"),
        "{log:?}"
    );
    assert_eq!(open.host.streams[&first], b"first");
    // `-ss` comes before `-i`, with the time.
    let args = ffmpeg_calls(&open.host)[1].clone();
    let ss = args.iter().position(|a| a == "-ss").unwrap();
    assert_eq!(args[ss + 1], "61.250");
    assert!(ss < args.iter().position(|a| a == "-i").unwrap());
    // The killed one doesn't report a failure.
    assert!(!names(&open.host, &play_id).contains(&"failed".to_owned()));
}

#[tokio::test]
async fn fr16_stop_kills_ffmpeg_closes_the_stream_and_forgets_the_play() {
    let mut open = opened("a.mkv", probe_json("mkv_h264_aac")).await;
    open.host.ffmpeg.push_back(script(&[b"x"], None));
    let played = play(&mut open).await;
    let (play_id, stream) = (
        played["playId"].as_str().unwrap().to_owned(),
        played["streamId"].as_str().unwrap().to_owned(),
    );
    let params = json!({ "playId": play_id });
    assert_matches("StopParams", &params);
    open.host
        .execute("bloom.play.stop", params.clone())
        .await
        .outcome
        .unwrap();
    assert!(open.host.log.contains(&"kill pr2".to_owned()));
    assert!(open.host.closed.contains(&stream));
    // Nothing is left to seek or stop.
    let again = open.host.execute("bloom.play.stop", params).await;
    assert!(again.outcome.is_err());
    let seek = open
        .host
        .execute("bloom.play.seek", json!({ "playId": play_id, "at": 1 }))
        .await;
    assert!(seek.outcome.is_err());
}

#[tokio::test]
async fn fr16_a_crash_reports_failed_with_the_last_stderr_lines() {
    let mut open = opened("a.mkv", probe_json("mkv_h264_aac")).await;
    let stderr: String = (1..=10).map(|n| format!("line {n}\n")).collect();
    open.host.ffmpeg.push_back(Script {
        chunks: vec![b"ftyp".to_vec()],
        stderr,
        exit: Some(1),
    });
    let played = play(&mut open).await;
    let play_id = played["playId"].as_str().unwrap().to_owned();
    let failed = open
        .host
        .wait_for(|p| p["playId"] == json!(play_id) && p["state"] == json!("failed"))
        .await;
    assert_matches("PlayState", &failed);
    assert_eq!(failed["error"]["code"], json!("bloom-ffmpeg-failed"));
    let message = failed["error"]["message"].as_str().unwrap();
    assert!(message.ends_with("line 10"), "{message}");
    assert!(
        !message.contains("line 4"),
        "only the last lines: {message}"
    );
    assert!(
        open.host
            .closed
            .contains(&played["streamId"].as_str().unwrap().to_owned())
    );
}

#[tokio::test]
async fn fr16_another_file_or_a_hidden_window_stops_the_running_ffmpeg() {
    let mut open = opened("a.mkv", probe_json("mkv_h264_aac")).await;
    open.host.ffmpeg.push_back(script(&[b"a"], None));
    open.host.ffmpeg.push_back(script(&[b"b"], None));
    let first = play(&mut open).await;
    let second = play(&mut open).await;
    let log = open.host.log.clone();
    let place = |entry: &str| log.iter().position(|line| line == entry).unwrap();
    assert!(place("kill pr2") < place("spawn pr4"), "{log:?}");
    assert!(
        open.host
            .closed
            .contains(&first["streamId"].as_str().unwrap().to_owned())
    );

    // Hiding the window stops the second one as well.
    open.host.notify("lifecycle.hidden", json!({})).await;
    open.host.wait_until(|host| host.closed.len() == 2).await;
    assert!(open.host.log.contains(&"kill pr4".to_owned()));
    assert!(
        open.host
            .closed
            .contains(&second["streamId"].as_str().unwrap().to_owned())
    );
}

#[tokio::test]
async fn fr17_without_ffmpeg_a_remux_says_it_is_missing() {
    let mut open = opened("a.mkv", probe_json("mkv_h264_aac")).await;
    open.host.ffmpeg_missing = true;
    let params = json!({ "id": open.id, "caps": webkit() });
    let response = open.host.execute("bloom.play", params).await;
    let error = serde_json::to_value(response.outcome.unwrap_err()).unwrap();
    assert_eq!(error["code"], json!(-32013));
    assert_eq!(error["data"]["code"], json!("bloom-ffmpeg-missing"));
    // The stream that was opened for it is closed again.
    assert_eq!(open.host.closed.len(), 1);
}

#[tokio::test]
async fn fr16_a_time_outside_the_file_is_refused() {
    let mut open = opened("a.mkv", probe_json("mkv_h264_aac")).await;
    open.host.ffmpeg.push_back(script(&[b"x"], None));
    let played = play(&mut open).await;
    for at in [json!(-1), json!(1e300)] {
        let response = open
            .host
            .execute(
                "bloom.play.seek",
                json!({ "playId": played["playId"], "at": at }),
            )
            .await;
        let error = serde_json::to_value(response.outcome.unwrap_err()).unwrap();
        assert_eq!(error["code"], json!(-32602), "{at}");
    }
}

fn have_ffmpeg() -> bool {
    ["ffmpeg", "ffprobe"].iter().all(|program| {
        std::process::Command::new(program)
            .arg("-version")
            .output()
            .is_ok_and(|out| out.status.success())
    })
}

/// A 60 s 1080p H.264/AAC Matroska file made with FFmpeg itself.
fn generate_mkv(path: &std::path::Path) {
    let made = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=1920x1080:rate=30")
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
        .args([
            "-t",
            "60",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-g",
            "60",
        ])
        .args(["-pix_fmt", "yuv420p", "-c:a", "aac"])
        .arg(path)
        .status();
    assert!(
        made.is_ok_and(|status| status.success()),
        "ffmpeg makes the file"
    );
}

#[tokio::test]
async fn nfr7_real_ffmpeg_remuxes_a_generated_mkv_to_first_bytes_fast_and_seeks_fast() {
    if !have_ffmpeg() {
        eprintln!("skipped: ffmpeg and ffprobe aren't on PATH (they always run in CI)");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("clip.mkv");
    generate_mkv(&file);
    let probe = std::process::Command::new("ffprobe")
        .args(bloom_core::play::probe_args(&file))
        .output()
        .unwrap();
    assert!(probe.status.success());
    let mut open = open_dir(dir, String::from_utf8(probe.stdout).unwrap()).await;
    open.host.real_ffmpeg = true;

    let began = Instant::now();
    let played = play(&mut open).await;
    assert_eq!(played["plan"], json!("remux"));
    let stream = played["streamId"].as_str().unwrap().to_owned();
    open.host
        .wait_until(|host| host.streams.get(&stream).is_some_and(|b| b.len() >= 8))
        .await;
    let first = began.elapsed();
    let bytes = open.host.streams[&stream].clone();
    assert_eq!(&bytes[4..8], b"ftyp", "fragmented MP4 starts with ftyp");
    open.host
        .wait_until(|host| {
            host.streams[&stream]
                .windows(4)
                .any(|window| window == b"moof")
        })
        .await;

    let began = Instant::now();
    let seeked = open
        .host
        .execute(
            "bloom.play.seek",
            json!({ "playId": played["playId"], "at": 30 }),
        )
        .await
        .outcome
        .unwrap();
    let second = seeked["streamId"].as_str().unwrap().to_owned();
    open.host
        .wait_until(|host| host.streams.get(&second).is_some_and(|b| b.len() >= 8))
        .await;
    let seek = began.elapsed();
    assert_eq!(&open.host.streams[&second][4..8], b"ftyp");
    eprintln!("MEASURED first bytes {first:?}, seek {seek:?}");
    assert!(
        first < Duration::from_secs(1),
        "NFR-7: first bytes {first:?}"
    );
    assert!(seek < Duration::from_millis(1500), "seek {seek:?}");
    // And the video part of what it wrote is the whole story: it ends.
    open.host
        .wait_for(|p| p["playId"] == played["playId"] && p["state"] == json!("ended"))
        .await;
}
