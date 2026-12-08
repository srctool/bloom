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
async fn fr1_without_a_project_folder_it_says_so() {
    let mut host = ready(Config::default()).await;
    let response = host.execute("bloom.open", json!({ "root": "" })).await;
    assert_eq!(code(response), -32004);
}

/// Opens with a filter and returns the answer.
async fn open_filtered(host: &mut Host, filter: &str, name: &str) -> Value {
    let params = json!({ "root": "", "filter": filter, "nameFilter": name });
    assert_matches("OpenParams", &params);
    result("OpenResult", host.execute("bloom.open", params).await)
}

async fn names(host: &mut Host, index_id: &Value) -> Vec<String> {
    let params = json!({ "indexId": index_id, "from": 0, "count": 10 });
    let page = result("ItemsResult", host.execute("bloom.items", params).await);
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn fr7_a_filter_is_an_index_of_its_own_beside_the_whole_one() {
    let dir = project();
    let mut host = ready(config(&dir)).await;
    let whole = json!(open(&mut host, "").await);

    let videos = open_filtered(&mut host, "videos", "").await;
    assert_ne!(videos["indexId"], whole);
    assert_eq!(videos["total"], json!(1));
    assert_eq!(videos["sections"], json!([{ "path": "clips", "count": 1 }]));
    assert_eq!(names(&mut host, &videos["indexId"]).await, ["a.mp4"]);
    // The whole one still answers, for a view that didn't ask for a filter.
    assert_eq!(names(&mut host, &whole).await.len(), 4);

    // The same filter again is the same index, so the grid and the folders list share it.
    let again = open_filtered(&mut host, "videos", "").await;
    assert_eq!(again["indexId"], videos["indexId"]);
    let all = open_filtered(&mut host, "all", "").await;
    assert_eq!(all["indexId"], whole);

    let named = open_filtered(&mut host, "images", "IMG1").await;
    assert_eq!(names(&mut host, &named["indexId"]).await, ["img10.png"]);
    let params = json!({ "indexId": named["indexId"], "from": 0, "count": 1 });
    let page = result("ItemsResult", host.execute("bloom.items", params).await);
    let params = json!({ "indexId": named["indexId"], "id": page["items"][0]["id"] });
    let found = result(
        "PositionResult",
        host.execute("bloom.position", params).await,
    );
    assert_eq!(found["index"], json!(0));
}

#[tokio::test]
async fn fr1_opening_after_the_walk_ended_says_it_is_done() {
    let dir = project();
    let mut host = ready(config(&dir)).await;
    open(&mut host, "").await;
    // A view that loads or reloads now, or sets a filter, would otherwise wait for ever.
    for (filter, found) in [("all", 4), ("images", 2)] {
        host.events.clear();
        let opened = open_filtered(&mut host, filter, "").await;
        let done = host
            .wait_for(|p| p["indexId"] == opened["indexId"] && p["done"] == json!(true))
            .await;
        assert_matches("IndexProgress", &done);
        assert_eq!(done["found"], json!(found));
    }
}

#[tokio::test]
async fn fr7_old_filters_are_forgotten_and_unknown_ones_refused() {
    let dir = project();
    let mut host = ready(config(&dir)).await;
    open(&mut host, "").await;

    let first = open_filtered(&mut host, "all", "a").await;
    for name in ["b", "c", "d", "e"] {
        open_filtered(&mut host, "all", name).await;
    }
    let params = json!({ "indexId": first["indexId"], "from": 0, "count": 1 });
    assert_eq!(code(host.execute("bloom.items", params).await), -32002);

    let unknown = json!({ "root": "", "filter": "gifs" });
    assert_eq!(code(host.execute("bloom.open", unknown).await), -32602);
}

#[tokio::test]
async fn fr8_media_is_the_hosts_streaming_url_for_the_file() {
    let dir = project();
    write(dir.path(), "clips/old/a b#1.png");
    let mut host = ready(config(&dir)).await;
    // A folder inside the project: the address is still relative to the project.
    let id = open(&mut host, "clips").await;
    let params = json!({ "indexId": id, "from": 0, "count": 10 });
    let page = result("ItemsResult", host.execute("bloom.items", params).await);
    let item = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"] == json!("a b#1.png"))
        .unwrap()
        .clone();

    let params = json!({ "id": item["id"] });
    assert_matches("MediaParams", &params);
    let media = result("MediaResult", host.execute("bloom.media", params).await);
    assert_eq!(media["url"], json!("http://127.0.0.1:1/s/1"));
    assert_eq!(host.streamed, ["croft://local/p1/clips/old/a b#1.png"]);

    let unknown = host.execute("bloom.media", json!({ "id": "nope" })).await;
    assert_eq!(code(unknown), -32002);
}

#[tokio::test]
async fn fr10_info_says_what_is_known_about_a_file() {
    let dir = project();
    write(dir.path(), "clips/film.mp4");
    let png = dir.path().join("clips/small.png");
    image::RgbImage::new(3, 2).save(&png).unwrap();
    let mut host = ready(config(&dir)).await;
    let id = open(&mut host, "clips").await;
    let params = json!({ "indexId": id, "from": 0, "count": 10 });
    let page = result("ItemsResult", host.execute("bloom.items", params).await);
    let item = |name: &str| {
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["name"] == json!(name))
            .unwrap()["id"]
            .clone()
    };

    let params = json!({ "id": item("small.png") });
    assert_matches("InfoParams", &params);
    let image = result("InfoResult", host.execute("bloom.info", params).await);
    assert_eq!(image["name"], json!("small.png"));
    assert_eq!(image["folder"], json!(""));
    assert_eq!(image["width"], json!(3));
    assert_eq!(image["height"], json!(2));
    assert_eq!(image["codec"], json!("PNG"));
    assert_eq!(image["size"], json!(std::fs::metadata(&png).unwrap().len()));
    assert!(image["modified"].as_u64().unwrap() > 0);

    let params = json!({ "id": item("film.mp4") });
    let video = result("InfoResult", host.execute("bloom.info", params).await);
    for unknown in ["width", "height", "durationMs", "codec"] {
        assert!(video.get(unknown).is_none(), "{unknown}: {video}");
    }

    std::fs::remove_file(&png).unwrap();
    let params = json!({ "id": item("small.png") });
    assert_eq!(code(host.execute("bloom.info", params).await), -32002);
    let unknown = host.execute("bloom.info", json!({ "id": "nope" })).await;
    assert_eq!(code(unknown), -32002);
}
