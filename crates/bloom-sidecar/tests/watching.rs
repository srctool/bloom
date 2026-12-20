// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `fs.watch`, the host's notices and `bloom.index.changed` (FR-11), each event checked against
//! `protocol/schema/bloom.json`.

#![allow(clippy::unwrap_used)]

mod common;

use std::path::Path;

use bloom_sidecar::Config;
use common::{Host, ready};
use serde_json::{Value, json};

const CHANGED: &str = "srctool.bloom.index.changed";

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

fn write(root: &Path, relative: &str, bytes: &[u8]) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// A project with `a.png` and `in/b.png`, opened and walked.
async fn opened() -> (tempfile::TempDir, Host) {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "a.png", b"a");
    write(dir.path(), "in/b.png", b"bb");
    let config = Config {
        project: Some(dir.path().to_path_buf()),
    };
    let mut host = ready(config).await;
    host.execute("bloom.open", json!({ "root": "" })).await;
    host.wait_for(|p| p["done"] == json!(true)).await;
    (dir, host)
}

/// Waits for the next change to the index `index_id`, and forgets it.
async fn change(host: &mut Host, index_id: &str) -> Value {
    let payload = host
        .wait_for(|p| p["indexId"] == json!(index_id) && p.get("added").is_some())
        .await;
    assert_matches("IndexChanged", &payload);
    let at = host.events.iter().position(|(_, p)| *p == payload).unwrap();
    assert_eq!(host.events.remove(at).0, CHANGED);
    payload
}

async fn notice(host: &mut Host, kind: &str, paths: &[&str]) {
    let uris: Vec<String> = paths
        .iter()
        .map(|p| format!("croft://local/p1/{p}"))
        .collect();
    let params = json!({
        "watchId": "w1",
        "root": "croft://local/p1/",
        "paths": uris,
        "kind": kind,
    });
    host.notify("fs.changed", params).await;
}

fn names(items: &Value) -> Vec<&str> {
    items
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["name"].as_str().unwrap())
        .collect()
}

async fn listed(host: &mut Host) -> Vec<String> {
    let params = json!({ "indexId": "1", "from": 0, "count": 100 });
    let page = host.execute("bloom.items", params).await.outcome.unwrap();
    names(&page["items"])
        .into_iter()
        .map(str::to_owned)
        .collect()
}

#[tokio::test]
async fn fr11_add_remove_rename_and_move_update_the_open_index() {
    let (dir, mut host) = opened().await;

    write(dir.path(), "c.png", b"ccc");
    notice(&mut host, "created", &["c.png"]).await;
    let added = change(&mut host, "1").await;
    assert_eq!(names(&added["added"]), ["c.png"]);
    assert_eq!(listed(&mut host).await, ["a.png", "c.png", "b.png"]);

    // The host may say only where the file went.
    std::fs::rename(dir.path().join("c.png"), dir.path().join("d.png")).unwrap();
    notice(&mut host, "renamed", &["d.png"]).await;
    let renamed = change(&mut host, "1").await;
    let id = added["added"][0]["id"].clone();
    assert_eq!(renamed["renamed"], json!([{ "id": id, "name": "d.png" }]));
    assert_eq!(renamed["added"], json!([]));
    assert_eq!(renamed["removed"], json!([]));

    std::fs::rename(dir.path().join("d.png"), dir.path().join("in/d.png")).unwrap();
    notice(&mut host, "renamed", &["d.png", "in/d.png"]).await;
    let moved = change(&mut host, "1").await;
    assert_eq!(moved["removed"], json!([id]));
    assert_eq!(moved["added"][0]["section"], json!("in"));

    std::fs::remove_dir_all(dir.path().join("in")).unwrap();
    notice(&mut host, "removed", &["in"]).await;
    let removed = change(&mut host, "1").await;
    assert_eq!(removed["removed"].as_array().unwrap().len(), 2);
    assert_eq!(listed(&mut host).await, ["a.png"]);
}

#[tokio::test]
async fn fr11_a_filtered_index_hears_only_what_matches_it() {
    let (dir, mut host) = opened().await;
    let params = json!({ "root": "", "nameFilter": "zoo" });
    let filtered = host.execute("bloom.open", params).await.outcome.unwrap();
    let filtered = filtered["indexId"].as_str().unwrap().to_owned();

    // A new name brings the file into the filter.
    std::fs::rename(dir.path().join("a.png"), dir.path().join("zoo.png")).unwrap();
    notice(&mut host, "renamed", &["zoo.png"]).await;
    let all = change(&mut host, "1").await;
    assert_eq!(all["renamed"].as_array().unwrap().len(), 1);
    let narrow = change(&mut host, &filtered).await;
    assert_eq!(names(&narrow["added"]), ["zoo.png"]);
    assert_eq!(narrow["renamed"], json!([]));

    std::fs::rename(dir.path().join("zoo.png"), dir.path().join("a.png")).unwrap();
    notice(&mut host, "renamed", &["a.png"]).await;
    let narrow = change(&mut host, &filtered).await;
    assert_eq!(narrow["removed"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn fr11_a_rescan_finds_what_no_notice_named() {
    let (dir, mut host) = opened().await;
    write(dir.path(), "in/new/c.png", b"ccc");
    std::fs::remove_file(dir.path().join("a.png")).unwrap();
    let params = json!({ "watchId": "w1", "root": "croft://local/p1/" });
    host.notify("fs.rescan", params).await;
    let payload = change(&mut host, "1").await;
    assert_eq!(names(&payload["added"]), ["c.png"]);
    assert_eq!(payload["removed"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn fr11_the_open_folder_is_watched_and_the_old_one_is_let_go() {
    let (_dir, mut host) = opened().await;
    host.wait_until(|h| !h.watched.is_empty()).await;
    assert_eq!(host.watched, ["croft://local/p1/"]);
    host.execute("bloom.open", json!({ "root": "in" })).await;
    host.wait_until(|h| h.watched.len() == 2 && !h.unwatched.is_empty())
        .await;
    assert_eq!(host.watched[1], "croft://local/p1/in");
    assert_eq!(host.unwatched, ["w1"]);
}
