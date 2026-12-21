// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `bloom.ffmpeg.status` and `bloom.ffmpeg.remove` (FR-17): where FFmpeg is found (the
//! `ffmpegPath` setting, then `PATH`, then the sprout's storage), its version, and removing what
//! Bloom keeps. The host here answers `-version` for the commands the test lists, as stubs.

#![allow(clippy::unwrap_used)]

mod common;

use std::fs;
use std::path::Path;

use bloom_core::ffmpeg::{DOWNLOADED, command_in, file_in};
use bloom_sidecar::Config;
use common::{Host, ready};
use serde_json::{Value, json};

pub fn assert_matches(definition: &str, value: &Value) {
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

fn banner(version: &str) -> String {
    format!(
        "ffmpeg version {version} Copyright (c) 2000-2026 the FFmpeg developers\nbuilt with x\n"
    )
}

async fn device() -> Host {
    ready(Config::default()).await
}

fn stub(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"stub").unwrap();
}

async fn status(host: &mut Host) -> Value {
    let reply = host.execute("bloom.ffmpeg.status", json!({})).await;
    let value = reply.outcome.unwrap();
    assert_matches("FfmpegStatus", &value);
    value
}

#[tokio::test]
async fn fr17_ffmpeg_on_path_is_the_system_one() {
    let mut host = device().await;
    host.versions.insert("ffmpeg".into(), banner("7.1.1"));
    let status = status(&mut host).await;
    assert_eq!(status["found"], json!(true));
    assert_eq!(status["source"], json!("system"));
    assert_eq!(status["path"], json!("ffmpeg"));
    assert_eq!(status["version"], json!("7.1.1"));
    // No hardware encoder works on this machine.
    assert_eq!(status["hardware"], json!([]));
    assert!(status.get("tooOld").is_none());
}

#[tokio::test]
async fn fr17_no_ffmpeg_anywhere_is_not_found() {
    let mut host = device().await;
    host.ffmpeg_missing = true;
    let status = status(&mut host).await;
    assert_eq!(status["found"], json!(false));
    // Get is offered where the shipped list has a build for this OS and CPU (not on macOS).
    let pinned = bloom_core::ffmpeg::pin_for(
        bloom_core::ffmpeg::PINS,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
    .is_some();
    assert_eq!(status["canGet"], json!(pinned));
    assert!(status.get("source").is_none());
}

#[tokio::test]
async fn fr17_with_no_pinned_build_get_is_not_offered() {
    let mut host = common::ready_with(Config::default(), Some(&[])).await;
    host.ffmpeg_missing = true;
    let status = status(&mut host).await;
    assert_eq!(status["found"], json!(false));
    assert_eq!(status["canGet"], json!(false));
}

#[tokio::test]
async fn fr17_a_hardware_encoder_that_works_is_listed() {
    let mut host = device().await;
    host.versions.insert("ffmpeg".into(), banner("7.1.1"));
    host.hardware_works = common_all_hardware();
    let status = status(&mut host).await;
    assert_eq!(status["hardware"].as_array().unwrap().len(), 1, "{status}");
}

fn common_all_hardware() -> Vec<String> {
    [
        "h264_videotoolbox",
        "h264_nvenc",
        "h264_qsv",
        "h264_vaapi",
        "h264_amf",
    ]
    .map(String::from)
    .to_vec()
}

#[tokio::test]
async fn fr17_a_release_that_is_too_old_is_reported() {
    let mut host = device().await;
    host.versions
        .insert("ffmpeg".into(), banner("4.4.2-0ubuntu1"));
    let status = status(&mut host).await;
    assert_eq!(status["version"], json!("4.4.2"));
    assert_eq!(status["tooOld"], json!(true));
}

#[tokio::test]
async fn fr17_a_downloaded_copy_is_used_when_path_has_none() {
    let mut host = device().await;
    host.ffmpeg_missing = true;
    stub(&file_in(host.storage.path(), DOWNLOADED, "ffmpeg"));
    host.versions
        .insert(command_in(DOWNLOADED, "ffmpeg"), banner("6.1"));
    let status = status(&mut host).await;
    assert_eq!(status["source"], json!("downloaded"));
    assert_eq!(status["path"], json!(command_in(DOWNLOADED, "ffmpeg")));
    assert_eq!(status["version"], json!("6.1"));
}

#[tokio::test]
async fn fr17_path_comes_before_a_downloaded_copy() {
    let mut host = device().await;
    stub(&file_in(host.storage.path(), DOWNLOADED, "ffmpeg"));
    host.versions.insert("ffmpeg".into(), banner("7.0"));
    host.versions
        .insert(command_in(DOWNLOADED, "ffmpeg"), banner("6.1"));
    let status = status(&mut host).await;
    assert_eq!(status["source"], json!("system"));
    assert_eq!(status["version"], json!("7.0"));
}

#[tokio::test]
async fn fr17_a_chosen_file_in_storage_comes_before_path() {
    let mut host = device().await;
    let chosen = host
        .storage
        .path()
        .join("mine")
        .join(bloom_core::ffmpeg::executable("ffmpeg"));
    stub(&chosen);
    host.settings
        .insert("ffmpegPath".into(), json!(chosen.to_string_lossy()));
    host.versions.insert("ffmpeg".into(), banner("7.0"));
    let relative = if cfg!(windows) {
        "mine/ffmpeg.exe"
    } else {
        "mine/ffmpeg"
    };
    host.versions.insert(relative.into(), banner("6.0"));
    let status = status(&mut host).await;
    assert_eq!(status["source"], json!("setting"));
    assert_eq!(status["path"], json!(relative));
    assert_eq!(status["version"], json!("6.0"));
    // The host is given the path relative to storage, never an absolute one.
    assert!(
        host.spawned
            .iter()
            .all(|(command, _)| !command.starts_with('/'))
    );
}

#[tokio::test]
async fn fr17_a_chosen_file_outside_storage_is_left_alone() {
    // Reading a path elsewhere needs an fs permission the manifest doesn't declare: it is
    // not attempted, and PATH stays in charge.
    let mut host = device().await;
    let elsewhere = tempfile::tempdir().unwrap();
    let picked = elsewhere
        .path()
        .join(bloom_core::ffmpeg::executable("ffmpeg"));
    stub(&picked);
    host.settings
        .insert("ffmpegPath".into(), json!(picked.to_string_lossy()));
    host.versions.insert("ffmpeg".into(), banner("7.0"));
    let status = status(&mut host).await;
    assert_eq!(status["source"], json!("system"));
    assert_eq!(
        fs::read_dir(host.storage.path()).unwrap().count(),
        0,
        "nothing was copied"
    );
}

#[tokio::test]
async fn fr17_a_chosen_file_that_isnt_there_leaves_path_in_charge() {
    let mut host = device().await;
    host.settings
        .insert("ffmpegPath".into(), json!("/nowhere/ffmpeg"));
    host.versions.insert("ffmpeg".into(), banner("7.0"));
    let status = status(&mut host).await;
    assert_eq!(status["source"], json!("system"));
}

#[tokio::test]
async fn fr17_remove_leaves_nothing_and_ffmpeg_is_missing_after() {
    let mut host = device().await;
    host.ffmpeg_missing = true;
    host.ffprobe_missing = true;
    stub(&file_in(host.storage.path(), DOWNLOADED, "ffmpeg"));
    stub(&file_in(host.storage.path(), DOWNLOADED, "ffprobe"));
    stub(&host.storage.path().join("downloading").join("part"));
    host.versions
        .insert(command_in(DOWNLOADED, "ffmpeg"), banner("6.1"));
    assert_eq!(status(&mut host).await["found"], json!(true));
    let removed = host
        .execute("bloom.ffmpeg.remove", json!({}))
        .await
        .outcome
        .unwrap();
    assert_matches("FfmpegRemoveResult", &removed);
    assert_eq!(fs::read_dir(host.storage.path()).unwrap().count(), 0);
    // The file is gone, so the host can't run it.
    host.versions.clear();
    assert_eq!(status(&mut host).await["found"], json!(false));
}

#[tokio::test]
async fn fr17_a_play_runs_the_downloaded_ffprobe_when_path_has_none() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.mkv"), b"x").unwrap();
    let mut host = ready(Config {
        project: Some(dir.path().to_path_buf()),
    })
    .await;
    host.ffmpeg_missing = true;
    host.ffprobe_missing = true;
    stub(&file_in(host.storage.path(), DOWNLOADED, "ffmpeg"));
    stub(&file_in(host.storage.path(), DOWNLOADED, "ffprobe"));
    let probe = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../bloom-core/tests/probe/mkv_h264_aac.json"),
    )
    .unwrap();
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
    let caps = json!({ "mime": [], "mse": ["video/mp4; codecs=\"avc1.640028\"", "video/mp4; codecs=\"mp4a.40.2\""] });
    let played = host
        .execute("bloom.play", json!({ "id": id, "caps": caps }))
        .await;
    played.outcome.unwrap();
    assert!(
        host.spawned
            .iter()
            .any(|(command, _)| command == &command_in(DOWNLOADED, "ffprobe")),
        "{:?}",
        host.spawned
    );
}
