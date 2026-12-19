// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `bloom.thumbs` and `bloom.thumbs.cancel` (FR-4, NFR-1). Until the host serves `streams`, a
//! stream's thumbnails arrive as events; every message is checked against the schema.

#![allow(clippy::unwrap_used)]

mod common;

use std::collections::BTreeMap;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bloom_sidecar::Config;
use common::{Host, ready};
use croft_protocol::Response;
use serde_json::{Value, json};

const THUMBS: &str = "srctool.bloom.thumbs";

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

fn result(definition: &str, response: Response) -> Value {
    let value = response.outcome.expect(definition);
    assert_matches(definition, &value);
    value
}

fn code(response: Response) -> i64 {
    let error = response.outcome.expect_err("an error");
    serde_json::to_value(&error).unwrap()["code"]
        .as_i64()
        .unwrap()
}

/// A project with `count` images and one broken file, opened. Returns the item ids by name.
async fn opened(count: usize) -> (tempfile::TempDir, Host, String, BTreeMap<String, String>) {
    let dir = tempfile::tempdir().unwrap();
    for n in 0..count {
        image::RgbImage::new(300, 200)
            .save(dir.path().join(format!("img{n}.png")))
            .unwrap();
    }
    std::fs::write(dir.path().join("broken.jpg"), b"not an image").unwrap();
    let mut host = ready(Config {
        project: Some(dir.path().to_path_buf()),
    })
    .await;
    let open = host.execute("bloom.open", json!({ "root": "" })).await;
    let index = open.outcome.unwrap()["indexId"]
        .as_str()
        .unwrap()
        .to_owned();
    host.wait_for(|p| p["done"] == json!(true)).await;
    let items = host
        .execute(
            "bloom.items",
            json!({ "indexId": index, "from": 0, "count": 1000 }),
        )
        .await;
    let ids = items.outcome.unwrap()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["name"].as_str().unwrap().to_owned(),
                i["id"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    host.events.clear();
    (dir, host, index, ids)
}

/// Waits for the stream to end and returns its thumbnails by item id.
async fn collect(host: &mut Host, stream: &str) -> BTreeMap<String, Value> {
    host.wait_for(|p| p["streamId"] == json!(stream) && p["done"] == json!(true))
        .await;
    let mut thumbs = BTreeMap::new();
    for (topic, payload) in &host.events {
        assert_eq!(topic, THUMBS);
        assert_matches("ThumbsEvent", payload);
        if payload["streamId"] == json!(stream) {
            for thumb in payload["thumbs"].as_array().unwrap() {
                thumbs.insert(thumb["id"].as_str().unwrap().to_owned(), thumb.clone());
            }
        }
    }
    thumbs
}

async fn request(host: &mut Host, index: &str, ids: &[&String], size: u8) -> String {
    let params = json!({ "indexId": index, "ids": ids, "size": size });
    assert_matches("ThumbsParams", &params);
    let answer = result("ThumbsResult", host.execute("bloom.thumbs", params).await);
    answer["streamId"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn fr4_thumbnails_arrive_for_every_item_and_a_broken_one_says_so() {
    let (_dir, mut host, index, ids) = opened(20).await;
    let all: Vec<&String> = ids.values().collect();
    let stream = request(&mut host, &index, &all, 1).await;
    let thumbs = collect(&mut host, &stream).await;

    assert_eq!(thumbs.len(), 21);
    assert_eq!(
        thumbs[&ids["broken.jpg"]]["error"],
        json!("bloom-thumb-decode-failed")
    );
    let webp = STANDARD
        .decode(thumbs[&ids["img3.png"]]["webp"].as_str().unwrap())
        .unwrap();
    let image = image::load_from_memory(&webp).unwrap();
    assert_eq!((image.width(), image.height()), (96, 64));
    // The cache is in the folder the host gave, not in the project.
    assert!(
        std::fs::read_dir(host.cache.path())
            .unwrap()
            .next()
            .is_some()
    );
}

#[tokio::test]
async fn fr4_an_unknown_item_fails_instead_of_being_waited_for() {
    let (_dir, mut host, index, ids) = opened(1).await;
    let unknown = "0".repeat(32);
    let stream = request(&mut host, &index, &[&unknown, &ids["img0.png"]], 2).await;
    let thumbs = collect(&mut host, &stream).await;
    assert!(thumbs[&unknown]["error"].is_string());
    assert!(thumbs[&ids["img0.png"]]["webp"].is_string());
}

#[tokio::test]
async fn fr4_a_cancelled_stream_ends_quietly_and_later_ones_still_work() {
    let (_dir, mut host, index, ids) = opened(40).await;
    let all: Vec<&String> = ids.values().collect();
    let first = request(&mut host, &index, &all, 5).await;
    let params = json!({ "streamId": first });
    assert_matches("ThumbsCancelParams", &params);
    result(
        "ThumbsCancelResult",
        host.execute("bloom.thumbs.cancel", params).await,
    );
    let seen = host
        .events
        .iter()
        .filter(|(_, p)| p["streamId"] == json!(first))
        .count();

    let second = request(&mut host, &index, &all[..2], 1).await;
    assert_eq!(collect(&mut host, &second).await.len(), 2);
    let later = host
        .events
        .iter()
        .filter(|(_, p)| p["streamId"] == json!(first))
        .count();
    // At most the one batch that was already on its way when the cancel arrived.
    assert!(later <= seen + 1, "{seen} then {later}");
    // Cancelling again is harmless.
    let again = host
        .execute("bloom.thumbs.cancel", json!({ "streamId": first }))
        .await;
    assert!(again.outcome.is_ok());
}

#[tokio::test]
async fn fr4_bad_requests_are_refused() {
    let (_dir, mut host, index, ids) = opened(1).await;
    let id = &ids["img0.png"];
    for (params, want) in [
        (json!({ "indexId": index, "ids": [id], "size": 0 }), -32602),
        (json!({ "indexId": index, "ids": [id], "size": 6 }), -32602),
        (
            json!({ "indexId": index, "ids": vec![id; 501], "size": 1 }),
            -32602,
        ),
        (json!({ "indexId": "nope", "ids": [id], "size": 1 }), -32002),
    ] {
        assert_eq!(code(host.execute("bloom.thumbs", params).await), want);
    }
}

#[tokio::test]
async fn fr4_thumbnails_are_made_when_the_host_names_no_cache_folder() {
    let (_dir, mut host, index, ids) = opened(1).await;
    host.unserved = vec!["storage.cachePath"];
    let args = json!({ "indexId": index, "ids": [ids["img0.png"]], "size": 1 });
    let asked = result("ThumbsResult", host.execute("bloom.thumbs", args).await);
    let thumbs = collect(&mut host, asked["streamId"].as_str().unwrap()).await;
    assert!(thumbs[&ids["img0.png"]]["webp"].is_string());
}

/// NFR-1 and NFR-5 over the 10,000-image folder (`pnpm gen:large`, or `$BLOOM_BENCH_DIR`): from
/// asking for the first screen to its first and its last thumbnail. Ignored: it needs the folder
/// and an idle machine to mean anything, and it only prints. Run it as
/// `/usr/bin/time -l cargo test -p bloom-sidecar --release --test thumb_methods -- --ignored --nocapture`
/// to read the peak memory too (the test host and the sidecar share one process, so it is an
/// upper bound).
#[tokio::test]
#[ignore = "needs the large folder; prints timings"]
async fn nfr1_first_thumbnails_of_the_large_folder() {
    let large = std::env::var_os("BLOOM_BENCH_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/large")
        });
    assert!(large.is_dir(), "run `pnpm gen:large` first: {large:?}");
    let mut host = ready(Config {
        project: Some(large),
    })
    .await;
    let opening = std::time::Instant::now();
    let open = host.execute("bloom.open", json!({ "root": "" })).await;
    let index = open.outcome.unwrap()["indexId"]
        .as_str()
        .unwrap()
        .to_owned();
    host.wait_for(|p| p["done"] == json!(true)).await;
    let walked = opening.elapsed();
    let items = host
        .execute(
            "bloom.items",
            json!({ "indexId": index, "from": 0, "count": 60 }),
        )
        .await;
    let ids: Vec<String> = items.outcome.unwrap()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .collect();
    let refs: Vec<&String> = ids.iter().collect();
    host.events.clear();
    let asked = std::time::Instant::now();
    let stream = request(&mut host, &index, &refs, 3).await;
    host.wait_for(|p| p["streamId"] == json!(stream)).await;
    let first = asked.elapsed();
    host.wait_for(|p| p["streamId"] == json!(stream) && p["done"] == json!(true))
        .await;
    println!(
        "walk {walked:.1?}; first thumbnail {first:.1?} after asking (NFR-1: 500 ms); all 60 {:.1?}",
        asked.elapsed()
    );
}
