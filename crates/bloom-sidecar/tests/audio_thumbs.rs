// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! FR-18: an audio file's tile shows its cover art, or a waveform when it has none. The real
//! FFmpeg makes the files and decodes them; with none installed the tests say so and stop (they
//! always run in CI, AGENTS.md §4).

#![allow(clippy::unwrap_used)]

mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Stdio};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bloom_sidecar::Config;
use common::{Host, ready};
use serde_json::{Value, json};

const THUMBS: &str = "srctool.bloom.thumbs";

fn have_ffmpeg() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn ffmpeg(dir: &Path, args: &[&str]) {
    let made = Command::new("ffmpeg")
        .current_dir(dir)
        .args(["-v", "error", "-y"])
        .args(args)
        .status()
        .unwrap();
    assert!(made.success(), "ffmpeg {args:?}");
}

/// A folder of audio: `cover.flac` and `cover.mp3` carry a red cover, `plain.opus` and `plain.wav`
/// have none, `silent.wav` is silence.
fn music() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    image::RgbImage::from_pixel(400, 400, image::Rgb([220, 20, 20]))
        .save(dir.path().join("cover.png"))
        .unwrap();
    let tone = ["-f", "lavfi", "-i", "sine=frequency=330:duration=2"];
    for (name, codec) in [("cover.flac", "flac"), ("cover.mp3", "libmp3lame")] {
        let mut args = tone.to_vec();
        args.extend([
            "-i",
            "cover.png",
            "-map",
            "0:a",
            "-map",
            "1:v",
            "-c:a",
            codec,
            "-c:v",
            "mjpeg",
            "-disposition:v",
            "attached_pic",
            name,
        ]);
        ffmpeg(dir.path(), &args);
    }
    let mut opus = tone.to_vec();
    opus.extend(["-c:a", "libopus", "plain.opus"]);
    ffmpeg(dir.path(), &opus);
    let mut wav = tone.to_vec();
    wav.push("plain.wav");
    ffmpeg(dir.path(), &wav);
    ffmpeg(
        dir.path(),
        &[
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=8000:cl=mono",
            "-t",
            "1",
            "silent.wav",
        ],
    );
    dir
}

async fn opened(dir: &Path, real: bool) -> (Host, String, BTreeMap<String, String>) {
    let mut host = ready(Config {
        project: Some(dir.to_path_buf()),
    })
    .await;
    host.real_ffmpeg = real;
    host.ffmpeg_missing = !real;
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
    (host, index, ids)
}

async fn thumbs(
    host: &mut Host,
    index: &str,
    ids: &BTreeMap<String, String>,
) -> BTreeMap<String, Value> {
    let all: Vec<&String> = ids.values().collect();
    let answer = host
        .execute(
            "bloom.thumbs",
            json!({ "indexId": index, "ids": all, "size": 3 }),
        )
        .await;
    let stream = answer.outcome.unwrap()["streamId"]
        .as_str()
        .unwrap()
        .to_owned();
    host.wait_for(|p| p["streamId"] == json!(stream) && p["done"] == json!(true))
        .await;
    let mut found = BTreeMap::new();
    for (topic, payload) in &host.events {
        assert_eq!(topic, THUMBS);
        if payload["streamId"] == json!(stream) {
            for thumb in payload["thumbs"].as_array().unwrap() {
                found.insert(thumb["id"].as_str().unwrap().to_owned(), thumb.clone());
            }
        }
    }
    found
}

fn picture(thumb: &Value) -> image::RgbImage {
    let webp = STANDARD.decode(thumb["webp"].as_str().unwrap()).unwrap();
    image::load_from_memory(&webp).unwrap().to_rgb8()
}

#[tokio::test]
async fn fr18_an_audio_tile_shows_its_cover_or_else_a_waveform() {
    if !have_ffmpeg() {
        eprintln!("skipped: ffmpeg isn't on PATH (it always runs in CI)");
        return;
    }
    let dir = music();
    let (mut host, index, ids) = opened(dir.path(), true).await;
    let found = thumbs(&mut host, &index, &ids).await;

    // The cover, whatever the container: a red square at the size-3 edge (256).
    for name in ["cover.flac", "cover.mp3"] {
        let image = picture(&found[&ids[name]]);
        assert_eq!(image.dimensions(), (256, 256), "{name}");
        let [r, g, _] = image.get_pixel(128, 128).0;
        assert!(r > 150 && g < 90, "{name}: the cover's red ({r}, {g})");
    }
    // No cover: the waveform, dark ground with light bars through the middle, 3:4.
    for name in ["plain.opus", "plain.wav"] {
        let image = picture(&found[&ids[name]]);
        assert_eq!(image.dimensions(), (256, 192), "{name}");
        assert!(
            image.get_pixel(128, 96)[0] > 120,
            "{name}: a bar at the middle"
        );
        assert!(image.get_pixel(128, 4)[0] < 80, "{name}: the ground above");
    }
    // Silence still draws (a flat line), and the cover images in the folder are not audio.
    assert_eq!(picture(&found[&ids["silent.wav"]]).dimensions(), (256, 192));
    // They are cached outside the project, like every thumbnail.
    assert!(
        std::fs::read_dir(host.cache.path())
            .unwrap()
            .next()
            .is_some()
    );
    assert!(!dir.path().join(".bloom").exists());
}

#[tokio::test]
async fn fr18_without_ffmpeg_an_audio_tile_has_no_thumbnail_and_the_images_still_do() {
    if !have_ffmpeg() {
        eprintln!("skipped: ffmpeg isn't on PATH (it always runs in CI)");
        return;
    }
    let dir = music();
    let (mut host, index, ids) = opened(dir.path(), false).await;
    let found = thumbs(&mut host, &index, &ids).await;
    for name in ["cover.flac", "plain.opus"] {
        assert_eq!(
            found[&ids[name]]["error"],
            json!("bloom-thumb-decode-failed"),
            "{name}"
        );
    }
    assert!(found[&ids["cover.png"]].get("webp").is_some());
}
