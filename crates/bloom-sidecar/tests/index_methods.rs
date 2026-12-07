// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `bloom.open`, `bloom.items`, `bloom.position` and `bloom.index.progress` (FR-1), each message
//! checked against `protocol/schema/bloom.json`.

#![allow(clippy::unwrap_used)]

mod common;

use std::path::Path;

use bloom_sidecar::Config;
use common::{Host, ready};
use croft_protocol::Response;
use serde_json::{Value, json};

const PROGRESS: &str = "srctool.bloom.index.progress";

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

fn write(root: &Path, relative: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b"x").unwrap();
}

fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for file in [
        "img10.png",
        "img2.png",
        "clips/a.mp4",
        "clips/old/b.flac",
        "notes.txt",
    ] {
        write(dir.path(), file);
    }
    dir
}

fn config(dir: &tempfile::TempDir) -> Config {
    Config {
        project: Some(dir.path().to_path_buf()),
    }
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

/// Opens `root` and waits for the walk to finish. Returns the index id.
async fn open(host: &mut Host, root: &str) -> String {
    let opened = result(
        "OpenResult",
        host.execute("bloom.open", json!({ "root": root })).await,
    );
    let id = opened["indexId"].as_str().unwrap().to_owned();
    host.wait_for(|p| p["indexId"] == json!(id) && p["done"] == json!(true))
        .await;
    id
}

#[tokio::test]
async fn fr1_open_walks_the_project_and_reports_progress() {
    let dir = project();
    let mut host = ready(config(&dir)).await;
    let id = open(&mut host, "").await;

    for (topic, payload) in &host.events {
        assert_eq!(topic, PROGRESS);
        assert_matches("IndexProgress", payload);
    }
    assert_eq!(host.events.last().unwrap().1["found"], json!(4));

    // Opening the same folder again is the same index, now complete.
    let again = result(
        "OpenResult",
        host.execute("bloom.open", json!({ "root": "." })).await,
    );
    assert_eq!(again["indexId"], json!(id));
    assert_eq!(again["total"], json!(4));
    assert_eq!(
        again["sections"],
        json!([
            { "path": "", "count": 2 },
            { "path": "clips", "count": 1 },
            { "path": "clips/old", "count": 1 },
        ])
    );
}

#[tokio::test]
async fn fr1_items_page_in_grid_order_and_position_finds_them() {
    let dir = project();
    let mut host = ready(config(&dir)).await;
    let id = open(&mut host, "").await;

    let params = json!({ "indexId": id, "from": 1, "count": 10 });
    assert_matches("ItemsParams", &params);
    let page = result("ItemsResult", host.execute("bloom.items", params).await);
    let items = page["items"].as_array().unwrap();
    let names: Vec<_> = items.iter().map(|i| i["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["img10.png", "a.mp4", "b.flac"]);
    assert_eq!(items[1]["section"], json!("clips"));
    assert_eq!(items[1]["kind"], json!("video"));
    assert_eq!(items[1]["size"], json!(1));
    assert!(items[1]["mtime"].as_i64().unwrap() > 0);

    let params = json!({ "indexId": id, "id": items[2]["id"] });
    assert_matches("PositionParams", &params);
    let found = result(
        "PositionResult",
        host.execute("bloom.position", params).await,
    );
    assert_eq!(found["index"], json!(3));
}

#[tokio::test]
async fn fr1_a_folder_inside_the_project_can_be_opened() {
    let dir = project();
    let mut host = ready(config(&dir)).await;
    let id = open(&mut host, "clips").await;
    let page = result(
        "ItemsResult",
        host.execute(
            "bloom.items",
            json!({ "indexId": id, "from": 0, "count": 10 }),
        )
        .await,
    );
    assert_eq!(page["items"][1]["section"], json!("old"));
}

#[tokio::test]
async fn fr1_a_root_outside_the_project_is_refused() {
    let dir = project();
    let mut host = ready(config(&dir)).await;
    for root in ["..", "clips/../..", "/", "/etc"] {
        let response = host.execute("bloom.open", json!({ "root": root })).await;
        assert_eq!(code(response), -32602, "{root}");
    }
    let missing = host
        .execute("bloom.open", json!({ "root": "nowhere" }))
        .await;
    assert_eq!(code(missing), -32002);
}

#[cfg(unix)]
#[tokio::test]
async fn fr1_a_link_leading_out_of_the_project_is_refused() {
    let dir = project();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("escape")).unwrap();
    let mut host = ready(config(&dir)).await;
    let response = host
        .execute("bloom.open", json!({ "root": "escape" }))
        .await;
    assert_eq!(code(response), -32602);
}

#[tokio::test]
async fn fr1_unknown_indexes_and_items_are_not_found() {
    let dir = project();
    let mut host = ready(config(&dir)).await;
    let id = open(&mut host, "").await;
    let items = json!({ "indexId": "nope", "from": 0, "count": 1 });
    assert_eq!(code(host.execute("bloom.items", items).await), -32002);
    let position = json!({ "indexId": id, "id": "0".repeat(32) });
    assert_eq!(code(host.execute("bloom.position", position).await), -32002);
    assert_eq!(code(host.execute("bloom.items", json!({})).await), -32602);
}

#[tokio::test]
async fn fr1_without_a_project_folder_or_with_a_filter_it_says_so() {
    let mut host = ready(Config::default()).await;
    let response = host.execute("bloom.open", json!({ "root": "" })).await;
    assert_eq!(code(response), -32004);

    let dir = project();
    let mut host = ready(config(&dir)).await;
    let filtered = json!({ "root": "", "filter": "videos" });
    assert_eq!(code(host.execute("bloom.open", filtered).await), -32004);
}
