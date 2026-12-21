// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! FR-4: a video's tile shows a frame FFmpeg makes (M2-9). The scripted host answers `ffmpeg`
//! with a picture or with nothing, so the arguments, the retry for a clip shorter than the seek,
//! the missing program and cancelling are tested without a real FFmpeg; one test at the end runs
//! the real one on MKV, AVI and WMV files and skips where there is none (it always runs in CI).

#![allow(clippy::unwrap_used)]

mod common;

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::Path;
use std::process::{Command, Stdio};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bloom_sidecar::Config;
use common::{Host, Script, ready};
use serde_json::{Value, json};

const THUMBS: &str = "srctool.bloom.thumbs";

/// A PNG as FFmpeg prints a frame: `width` by `height`, all one colour.
fn png(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::RgbImage::from_pixel(width, height, image::Rgb(rgb))
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes
}

fn frame(rgb: [u8; 3]) -> Script {
    Script {
        chunks: vec![png(160, 90, rgb)],
        exit: Some(0),
        ..Script::default()
    }
}

/// Past the end of a short clip FFmpeg exits cleanly and prints nothing.
fn nothing() -> Script {
    Script {
        exit: Some(0),
        ..Script::default()
    }
}

async fn opened(
    dir: &Path,
    setup: impl FnOnce(&mut Host),
) -> (Host, String, BTreeMap<String, String>) {
    let mut host = ready(Config {
        project: Some(dir.to_path_buf()),
    })
    .await;
    setup(&mut host);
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

async fn ask(host: &mut Host, index: &str, ids: &[&String], size: u8) -> String {
    let answer = host
        .execute(
            "bloom.thumbs",
            json!({ "indexId": index, "ids": ids, "size": size }),
        )
        .await;
    answer.outcome.unwrap()["streamId"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn collect(host: &mut Host, stream: &str) -> BTreeMap<String, Value> {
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

/// A folder of files that only have a video's name: the scripted FFmpeg never reads them.
fn folder(names: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for name in names {
        std::fs::write(dir.path().join(name), b"not really a video").unwrap();
    }
    dir
}

fn frame_runs(host: &Host) -> Vec<Vec<String>> {
    host.spawned
        .iter()
        .filter(|(command, args)| command == "ffmpeg" && args.iter().any(|a| a == "-sn"))
        .map(|(_, args)| args.clone())
        .collect()
}

#[tokio::test]
async fn fr4_a_video_tile_gets_the_frame_ffmpeg_prints_at_the_tile_size() {
    let dir = folder(&["clip.mkv"]);
    let (mut host, index, ids) = opened(dir.path(), |host| {
        host.ffmpeg.push_back(frame([200, 30, 30]))
    })
    .await;
    let stream = ask(&mut host, &index, &[&ids["clip.mkv"]], 1).await;
    let found = collect(&mut host, &stream).await;

    // 160x90 fits the size-1 edge (96) by width: 96x54, and it is the frame's colour.
    let image = picture(&found[&ids["clip.mkv"]]);
    assert_eq!(image.dimensions(), (96, 54));
    let [r, g, _] = image.get_pixel(48, 27).0;
    assert!(r > 150 && g < 80, "the frame's red ({r}, {g})");

    let runs = frame_runs(&host);
    assert_eq!(runs.len(), 1, "one frame, one FFmpeg");
    let args = &runs[0];
    let seek = args.iter().position(|a| a == "-ss").unwrap();
    assert_eq!(args[seek + 1], "1.000");
    assert!(args.iter().any(|a| a.contains("min(96,iw)")));
    assert!(args.iter().any(|a| a.ends_with("clip.mkv")));
    // Cached outside the project, like every thumbnail.
    assert!(
        std::fs::read_dir(host.cache.path())
            .unwrap()
            .next()
            .is_some()
    );
    assert!(!dir.path().join(".bloom").exists());
}

#[tokio::test]
async fn fr4_a_clip_shorter_than_the_seek_gets_its_first_frame() {
    let dir = folder(&["short.avi"]);
    let (mut host, index, ids) = opened(dir.path(), |host| {
        host.ffmpeg.push_back(nothing());
        host.ffmpeg.push_back(frame([20, 20, 200]));
    })
    .await;
    let stream = ask(&mut host, &index, &[&ids["short.avi"]], 2).await;
    let found = collect(&mut host, &stream).await;

    let [_, _, b] = picture(&found[&ids["short.avi"]]).get_pixel(10, 10).0;
    assert!(b > 150, "the second picture's blue ({b})");
    let times: Vec<String> = frame_runs(&host)
        .iter()
        .map(|args| args[args.iter().position(|a| a == "-ss").unwrap() + 1].clone())
        .collect();
    assert_eq!(times, ["1.000", "0.000"]);
}

#[tokio::test]
async fn fr4_a_file_ffmpeg_cannot_read_keeps_its_placeholder() {
    let dir = folder(&["bad.wmv"]);
    let failed = Script {
        stderr: "Invalid data found\n".to_owned(),
        exit: Some(1),
        ..Script::default()
    };
    let (mut host, index, ids) = opened(dir.path(), |host| {
        host.ffmpeg.push_back(failed.clone());
        host.ffmpeg.push_back(failed);
    })
    .await;
    let stream = ask(&mut host, &index, &[&ids["bad.wmv"]], 1).await;
    let found = collect(&mut host, &stream).await;
    assert_eq!(
        found[&ids["bad.wmv"]]["error"],
        json!("bloom-thumb-decode-failed")
    );
}

#[tokio::test]
async fn fr4_without_ffmpeg_a_video_tile_keeps_its_placeholder_and_images_still_get_thumbnails() {
    let dir = folder(&["clip.mkv"]);
    image::RgbImage::new(300, 200)
        .save(dir.path().join("photo.png"))
        .unwrap();
    let (mut host, index, ids) = opened(dir.path(), |host| host.ffmpeg_missing = true).await;
    let stream = ask(&mut host, &index, &[&ids["clip.mkv"], &ids["photo.png"]], 1).await;
    let found = collect(&mut host, &stream).await;
    assert_eq!(
        found[&ids["clip.mkv"]]["error"],
        json!("bloom-thumb-decode-failed")
    );
    assert!(found[&ids["photo.png"]]["webp"].is_string());
}

#[tokio::test]
async fn nfr1_a_cancelled_stream_of_videos_stops_asking_ffmpeg() {
    let names: Vec<String> = (0..30).map(|n| format!("v{n:02}.mkv")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let dir = folder(&refs);
    let (mut host, index, ids) = opened(dir.path(), |host| {
        for _ in 0..30 {
            host.ffmpeg.push_back(frame([10, 120, 10]));
        }
    })
    .await;
    let all: Vec<&String> = ids.values().collect();
    let stream = ask(&mut host, &index, &all, 1).await;
    let cancel = host
        .execute("bloom.thumbs.cancel", json!({ "streamId": stream }))
        .await;
    assert!(cancel.outcome.is_ok());
    let asked = frame_runs(&host).len();
    assert!(
        asked < 30,
        "a cancel before the queue was worked through leaves videos unasked ({asked})"
    );
    // A later request still works: the cancel didn't wedge the queue or the FFmpeg gate. The
    // scripts the cancelled stream left unused may all have been taken, so it brings its own.
    host.ffmpeg.push_back(frame([10, 120, 10]));
    let again = ask(&mut host, &index, &[&ids["v00.mkv"]], 1).await;
    let found = collect(&mut host, &again).await;
    assert!(found.contains_key(&ids["v00.mkv"]));
}

fn have_ffmpeg() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Two seconds of a test picture in the container `name` says, with the codec the format needs.
fn make(dir: &Path, name: &str, codec: &[&str]) {
    let made = Command::new("ffmpeg")
        .current_dir(dir)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("color=c=0xc81e1e:s=320x180:r=10:d=2")
        .args(codec)
        .arg(name)
        .status()
        .unwrap();
    assert!(made.success(), "ffmpeg makes {name}");
}

#[tokio::test]
async fn fr4_real_ffmpeg_gives_mkv_avi_and_wmv_files_a_frame() {
    if !have_ffmpeg() {
        eprintln!("skipped: ffmpeg isn't on PATH (it always runs in CI)");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    make(
        dir.path(),
        "a.mkv",
        &["-c:v", "libx264", "-pix_fmt", "yuv420p"],
    );
    make(dir.path(), "b.avi", &["-c:v", "mpeg4"]);
    make(dir.path(), "c.wmv", &["-c:v", "wmv2"]);
    // Shorter than the one second the frame is taken at: the first frame is the fallback.
    make(
        dir.path(),
        "tiny.mkv",
        &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-frames:v", "3"],
    );
    let (mut host, index, ids) = opened(dir.path(), |host| {
        host.real_ffmpeg = true;
    })
    .await;
    let all: Vec<&String> = ids.values().collect();
    let stream = ask(&mut host, &index, &all, 3).await;
    let found = collect(&mut host, &stream).await;
    for name in ["a.mkv", "b.avi", "c.wmv", "tiny.mkv"] {
        let image = picture(&found[&ids[name]]);
        assert_eq!(image.dimensions(), (256, 144), "{name}");
        let [r, g, _] = image.get_pixel(128, 72).0;
        assert!(r > 150 && g < 90, "{name}: the picture's red ({r}, {g})");
    }
}
