// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `bloom.open`, `bloom.items`, `bloom.position` and `bloom.index.progress` (FR-1), each message
//! checked against `protocol/schema/bloom.json`.

#![allow(clippy::unwrap_used)]

mod common;

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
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

#[tokio::test]
async fn a_view_calls_a_method_by_name() {
    let dir = project();
    let mut host = ready(config(&dir)).await;
    let opened = result(
        "OpenResult",
        host.request("bloom.open", Some(json!({ "root": "" })))
            .await,
    );
    assert!(opened["indexId"].is_string());
}

#[tokio::test]
async fn fr1_the_host_says_where_the_project_is() {
    let dir = project();
    let mut host = ready(Config::default()).await;
    host.local = Some(dir.path().to_path_buf());
    let id = open(&mut host, "").await;
    assert_eq!(host.located, ["croft://local/p1/"]);
    let done = host
        .wait_for(|p| p["indexId"] == json!(id) && p["done"] == json!(true))
        .await;
    assert_eq!(done["found"], json!(4));
}

#[tokio::test]
async fn fr1_a_host_that_cannot_say_where_the_project_is_is_not_available() {
    let mut host = ready(Config::default()).await;
    let response = host.execute("bloom.open", json!({ "root": "" })).await;
    let error = response.outcome.expect_err("an error");
    assert!(error.message.contains("folder"), "{}", error.message);
}

/// A host like Croft today: no streaming addresses.
async fn opened_without_streaming(dir: &tempfile::TempDir) -> (Host, Value) {
    let mut host = ready(config(dir)).await;
    host.unserved = vec!["fs.streamUrl", "storage.cachePath"];
    let id = open(&mut host, "").await;
    let params = json!({ "indexId": id, "from": 0, "count": 100 });
    let page = result("ItemsResult", host.execute("bloom.items", params).await);
    (host, page)
}

fn id_of(page: &Value, name: &str) -> Value {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"] == json!(name))
        .unwrap()["id"]
        .clone()
}

fn data_bytes(url: &str, mime: &str) -> Vec<u8> {
    let data = url
        .strip_prefix(&format!("data:{mime};base64,"))
        .unwrap_or_else(|| panic!("a {mime} data URL, got {:.60}", url));
    STANDARD.decode(data).unwrap()
}

#[tokio::test]
async fn fr8_without_streaming_a_small_image_is_sent_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    image::RgbImage::new(3, 2)
        .save(dir.path().join("a.png"))
        .unwrap();
    let (mut host, page) = opened_without_streaming(&dir).await;

    let args = json!({ "id": id_of(&page, "a.png") });
    let media = result("MediaResult", host.execute("bloom.media", args).await);
    let sent = data_bytes(media["url"].as_str().unwrap(), "image/png");
    assert_eq!(sent, std::fs::read(dir.path().join("a.png")).unwrap());
}

#[tokio::test]
async fn fr8_without_streaming_a_large_image_is_sent_scaled_down() {
    let dir = tempfile::tempdir().unwrap();
    // Noise, so it stays large as a PNG.
    let mut seed = 1u32;
    image::RgbImage::from_fn(3000, 1500, |_, _| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let [r, g, b, _] = seed.to_le_bytes();
        image::Rgb([r, g, b])
    })
    .save(dir.path().join("big.png"))
    .unwrap();
    let (mut host, page) = opened_without_streaming(&dir).await;

    let args = json!({ "id": id_of(&page, "big.png") });
    let media = result("MediaResult", host.execute("bloom.media", args).await);
    let sent = data_bytes(media["url"].as_str().unwrap(), "image/webp");
    let preview = image::load_from_memory(&sent).unwrap();
    assert_eq!((preview.width(), preview.height()), (2560, 1280));
}

#[tokio::test]
async fn fr8_without_streaming_video_and_unreadable_images_say_why() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "a.mp4");
    write(dir.path(), "b.heic");
    let (mut host, page) = opened_without_streaming(&dir).await;

    for (name, words) in [("a.mp4", "needs Croft streaming"), ("b.heic", "can't show")] {
        let args = json!({ "id": id_of(&page, name) });
        let error = host.execute("bloom.media", args).await.outcome.unwrap_err();
        assert!(error.message.contains(words), "{name}: {}", error.message);
    }
}

/// Noise, so the PNG stays large.
fn noise(width: u32, height: u32, path: &std::path::Path) {
    let mut seed = 1u32;
    image::RgbImage::from_fn(width, height, |_, _| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let [r, g, b, _] = seed.to_le_bytes();
        image::Rgb([r, g, b])
    })
    .save(path)
    .unwrap();
}

#[tokio::test]
async fn fr4_a_small_image_gets_the_host_stream() {
    let dir = tempfile::tempdir().unwrap();
    image::RgbImage::new(3, 2)
        .save(dir.path().join("a.png"))
        .unwrap();
    let mut host = ready(config(&dir)).await;
    let id = open(&mut host, "").await;
    let params = json!({ "indexId": id, "from": 0, "count": 100 });
    let page = result("ItemsResult", host.execute("bloom.items", params).await);

    let args = json!({ "id": id_of(&page, "a.png") });
    let media = result("MediaResult", host.execute("bloom.media", args).await);
    assert_eq!(media["url"], json!("http://127.0.0.1:1/s/1"));
}

#[tokio::test]
async fn fr4_an_image_between_8_and_64_mib_gets_the_host_stream() {
    let dir = tempfile::tempdir().unwrap();
    // 3000 x 1500 noise is about 13 MB: Croft 0.3.0 cut such a file off, 0.4.0 serves it whole.
    noise(3000, 1500, &dir.path().join("big.png"));
    let size = std::fs::metadata(dir.path().join("big.png")).unwrap().len();
    assert!(size > 8 * 1024 * 1024 && size < 64 * 1024 * 1024);
    let mut host = ready(config(&dir)).await;
    let id = open(&mut host, "").await;
    let params = json!({ "indexId": id, "from": 0, "count": 100 });
    let page = result("ItemsResult", host.execute("bloom.items", params).await);

    let args = json!({ "id": id_of(&page, "big.png") });
    let media = result("MediaResult", host.execute("bloom.media", args).await);
    assert_eq!(media["url"], json!("http://127.0.0.1:1/s/1"));
}

#[tokio::test]
async fn fr4_an_image_over_64_mib_gets_a_preview_not_the_stream() {
    let dir = tempfile::tempdir().unwrap();
    // 5000 x 5000 noise is about 75 MB, over Croft's whole-file limit for a plain GET.
    noise(5000, 5000, &dir.path().join("huge.png"));
    assert!(
        std::fs::metadata(dir.path().join("huge.png"))
            .unwrap()
            .len()
            > 64 * 1024 * 1024
    );
    let mut host = ready(config(&dir)).await;
    let id = open(&mut host, "").await;
    let params = json!({ "indexId": id, "from": 0, "count": 100 });
    let page = result("ItemsResult", host.execute("bloom.items", params).await);

    let args = json!({ "id": id_of(&page, "huge.png") });
    let media = result("MediaResult", host.execute("bloom.media", args).await);
    let sent = data_bytes(media["url"].as_str().unwrap(), "image/webp");
    let preview = image::load_from_memory(&sent).unwrap();
    assert_eq!((preview.width(), preview.height()), (2560, 2560));
    assert!(host.streamed.is_empty(), "the stream was never asked for");
}
