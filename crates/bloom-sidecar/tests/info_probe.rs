// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! FR-4, FR-10: a video's or sound's length (and size and codec) in `bloom.info` come from the
//! one `ffprobe` the player uses, so the grid can show the length of a video the webview can't
//! read (M2-9). Without `ffprobe` the fields are left out, as before.

#![allow(clippy::unwrap_used)]

mod common;

use bloom_sidecar::Config;
use common::ready;
use serde_json::{Value, json};

fn probe_json(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../bloom-core/tests/probe/{name}.json"));
    std::fs::read_to_string(path).unwrap()
}

fn assert_matches(value: &Value) {
    let mut schema: Value =
        serde_json::from_str(include_str!("../../../protocol/schema/bloom.json")).unwrap();
    schema["$ref"] = json!("#/definitions/InfoResult");
    let validator = jsonschema::validator_for(&schema).unwrap();
    let errors: Vec<String> = validator
        .iter_errors(value)
        .map(|e| e.to_string())
        .collect();
    assert!(errors.is_empty(), "InfoResult: {errors:?} in {value}");
}

async fn info(name: &str, probe: Option<&str>) -> Value {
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
    let answer = host.execute("bloom.info", json!({ "id": id })).await;
    let value = answer.outcome.unwrap();
    assert_matches(&value);
    value
}

#[tokio::test]
async fn fr4_a_videos_length_size_and_codec_come_from_the_probe() {
    let video = info("film.wmv", Some("wmv_vc1_wma")).await;
    assert_eq!(video["durationMs"], json!(241_000));
    assert_eq!(video["width"], json!(1280));
    assert_eq!(video["height"], json!(720));
    assert_eq!(video["codec"], json!("wmv3"));
}

#[tokio::test]
async fn fr4_a_sounds_length_comes_from_the_probe() {
    let sound = info("song.mp3", Some("mp3")).await;
    assert_eq!(sound["durationMs"], json!(187_000));
    assert_eq!(sound["codec"], json!("mp3"));
    assert!(sound.get("width").is_none());
}

#[tokio::test]
async fn fr4_without_ffprobe_the_video_fields_are_left_out() {
    let video = info("film.mkv", None).await;
    for unknown in ["width", "height", "durationMs", "codec"] {
        assert!(video.get(unknown).is_none(), "{unknown}: {video}");
    }
}

#[tokio::test]
async fn fr4_a_file_ffprobe_cannot_read_still_has_its_name_and_size() {
    let video = info("film.mkv", Some("no_streams")).await;
    assert_eq!(video["name"], json!("film.mkv"));
    assert!(video.get("codec").is_none());
}
