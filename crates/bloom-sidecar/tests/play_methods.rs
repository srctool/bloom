// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `bloom.play` (FR-16): the sidecar runs `ffprobe` through the host's `process` API, picks the
//! plan from what it prints and what the viewer can play, and answers the direct plan with the
//! host's streaming address. The host here plays `process` from the `ffprobe` JSON files of
//! `bloom-core`'s tests, so no FFmpeg is needed.

#![allow(clippy::unwrap_used)]

mod common;

use bloom_sidecar::Config;
use common::{Host, ready};
use croft_protocol::Response;
use serde_json::{Value, json};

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

/// WebKit on macOS, as the viewer would report it.
fn webkit() -> Value {
    json!({
        "mime": [
            "video/mp4; codecs=\"avc1.640028\"",
            "video/mp4; codecs=\"mp4a.40.2\"",
            "audio/mpeg",
        ],
        "mse": [
            "video/mp4; codecs=\"avc1.640028\"",
            "video/mp4; codecs=\"mp4a.40.2\"",
        ],
    })
}

struct Opened {
    host: Host,
    id: Value,
    dir: tempfile::TempDir,
}

/// A project with one file called `name`, opened, with `ffprobe` printing `probe` (`None`: no
/// `ffprobe` on the device).
async fn opened(name: &str, probe: Option<&str>) -> Opened {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(name), b"x").unwrap();
    let mut host = ready(Config {
        project: Some(dir.path().to_path_buf()),
    })
    .await;
    host.ffprobe = probe.map(probe_json);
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

async fn play(open: &mut Opened, caps: Value) -> Response {
    let params = json!({ "id": open.id, "caps": caps });
    assert_matches("PlayParams", &params);
    open.host.execute("bloom.play", params).await
}

fn error_of(response: Response) -> (i64, String, Value) {
    let error = serde_json::to_value(response.outcome.unwrap_err()).unwrap();
    (
        error["code"].as_i64().unwrap(),
        error["message"].as_str().unwrap().to_owned(),
        error["data"].clone(),
    )
}

#[tokio::test]
async fn fr16_a_file_the_webview_plays_gets_the_direct_plan_and_the_streaming_address() {
    let mut open = opened("a.mp4", Some("mp4_h264_aac")).await;
    let played = play(&mut open, webkit()).await.outcome.unwrap();
    assert_matches("PlayResult", &played);
    assert_eq!(played["plan"], json!("direct"));
    assert_eq!(played["mime"], json!("video/mp4"));
    assert_eq!(played["url"], json!("http://127.0.0.1:1/s/1"));
    assert_eq!(played["durationMs"], json!(62_480));
    assert_eq!(open.host.streamed, ["croft://local/p1/a.mp4"]);
    // The host was asked for `ffprobe` by name, with the file's own path as the last argument.
    let (command, args) = &open.host.spawned[0];
    assert_eq!(command, "ffprobe");
    assert_eq!(
        args.last().unwrap(),
        &open.dir.path().join("a.mp4").to_string_lossy()
    );
    assert!(args.contains(&"json".to_owned()));
}

#[tokio::test]
async fn fr16_a_container_the_webview_lacks_gets_remux_and_a_codec_it_lacks_gets_transcode() {
    for (file, probe, plan, mime) in [
        (
            "a.mkv",
            "mkv_h264_aac",
            "remux",
            "video/mp4; codecs=\"avc1.640029,mp4a.40.2\"",
        ),
        (
            "a.avi",
            "avi_mpeg4",
            "transcode",
            "video/mp4; codecs=\"avc1.640028,mp4a.40.2\"",
        ),
        (
            "a.mkv",
            "mkv_hevc_main10_hdr",
            "transcode",
            "video/mp4; codecs=\"avc1.640028,mp4a.40.2\"",
        ),
    ] {
        let mut open = opened(file, Some(probe)).await;
        let played = play(&mut open, webkit()).await.outcome.unwrap();
        assert_matches("PlayResult", &played);
        assert_eq!(played["plan"], json!(plan), "{probe}");
        assert_eq!(played["mime"], json!(mime), "{probe}");
        // The stream follows with M2-3: no address now, and the host wasn't asked for one.
        assert!(played.get("url").is_none(), "{probe}");
        assert!(open.host.streamed.is_empty(), "{probe}");
    }
}

#[tokio::test]
async fn fr16_the_tracks_come_from_the_probe() {
    let mut open = opened("a.mkv", Some("mkv_h264_two_audio_srt")).await;
    let played = play(&mut open, webkit()).await.outcome.unwrap();
    assert_matches("PlayResult", &played);
    assert_eq!(
        played["tracks"],
        json!({
            "audio": [
                { "id": 1, "codec": "aac", "language": "eng", "title": "English", "channels": 2, "default": true },
                { "id": 2, "codec": "aac", "language": "fra", "title": "Francais", "channels": 2, "default": false },
            ],
            "subtitles": [
                { "id": 3, "codec": "subrip", "language": "eng", "title": "English", "image": false },
                { "id": 4, "codec": "hdmv_pgs_subtitle", "language": "fra", "title": "Francais", "image": true },
            ],
        })
    );
}

#[tokio::test]
async fn fr16_each_play_has_an_id_of_its_own() {
    let mut open = opened("a.mp4", Some("mp4_h264_aac")).await;
    let first = play(&mut open, webkit()).await.outcome.unwrap();
    let second = play(&mut open, webkit()).await.outcome.unwrap();
    assert_ne!(first["playId"], second["playId"]);
}

#[tokio::test]
async fn fr16_output_that_arrives_before_the_answer_is_not_lost() {
    let mut open = opened("a.mkv", Some("mkv_h264_aac")).await;
    open.host.output_first = true;
    let played = play(&mut open, webkit()).await.outcome.unwrap();
    assert_eq!(played["plan"], json!("remux"));
}

#[tokio::test]
async fn fr16_a_long_answer_is_read_whole() {
    // More than one 16 KiB chunk, as a file with many streams may give.
    let mut open = opened("a.mkv", Some("mkv_h264_aac")).await;
    let mut probe: Value = serde_json::from_str(&open.host.ffprobe.clone().unwrap()).unwrap();
    probe["format"]["tags"] = json!({ "comment": "x".repeat(40_000) });
    open.host.ffprobe = Some(probe.to_string());
    let played = play(&mut open, webkit()).await.outcome.unwrap();
    assert_eq!(played["plan"], json!("remux"));
}

#[tokio::test]
async fn fr16_without_ffprobe_a_file_the_webview_may_play_is_still_tried_directly() {
    let mut open = opened("a.mp4", None).await;
    let played = play(&mut open, webkit()).await.outcome.unwrap();
    assert_matches("PlayResult", &played);
    assert_eq!(played["plan"], json!("direct"));
    assert_eq!(played["url"], json!("http://127.0.0.1:1/s/1"));
    // Nothing is known about the streams or the length.
    assert!(played.get("durationMs").is_none());
    assert_eq!(played["tracks"], json!({ "audio": [], "subtitles": [] }));
}

#[tokio::test]
async fn fr16_without_ffprobe_another_container_is_unsupported() {
    let mut open = opened("a.mkv", None).await;
    let (code, message, data) = error_of(play(&mut open, webkit()).await);
    assert_eq!(code, -32011);
    assert_eq!(data["code"], json!("bloom-video-play-unsupported"));
    assert!(message.contains("without FFmpeg"), "{message}");
    assert!(open.host.streamed.is_empty());
}

#[tokio::test]
async fn fr16_a_file_ffprobe_cannot_read_is_unsupported_with_its_reason() {
    let mut open = opened("a.mkv", Some("mkv_h264_aac")).await;
    open.host.ffprobe_exit = 1;
    open.host.ffprobe_stderr = "a.mkv: Invalid data found when processing input\n".to_owned();
    let (code, message, data) = error_of(play(&mut open, webkit()).await);
    assert_eq!(code, -32011);
    assert_eq!(data["code"], json!("bloom-video-play-unsupported"));
    assert!(message.contains("Invalid data found"), "{message}");
}

#[tokio::test]
async fn fr16_a_viewer_that_cannot_take_a_converted_stream_gets_unsupported() {
    let mut open = opened("a.avi", Some("avi_mpeg4")).await;
    let caps = json!({ "mime": ["video/mp4; codecs=\"avc1.640028\""], "mse": [] });
    let (code, message, _) = error_of(play(&mut open, caps).await);
    assert_eq!(code, -32011);
    assert!(message.contains("H.264 and AAC"), "{message}");
}

#[tokio::test]
async fn fr16_a_host_without_stream_addresses_cannot_play_directly() {
    let mut open = opened("a.mp4", Some("mp4_h264_aac")).await;
    open.host.unserved = vec!["fs.streamUrl"];
    let (code, ..) = error_of(play(&mut open, webkit()).await);
    assert_eq!(code, -32004);
}

#[tokio::test]
async fn fr16_a_picture_and_an_unknown_item_are_not_played() {
    let mut open = opened("a.png", Some("mp4_h264_aac")).await;
    let (code, ..) = error_of(play(&mut open, webkit()).await);
    assert_eq!(code, -32602);
    assert!(open.host.spawned.is_empty(), "no ffprobe for a picture");

    let params = json!({ "id": "nope", "caps": webkit() });
    let (code, ..) = error_of(open.host.execute("bloom.play", params).await);
    assert_eq!(code, -32002);
}
