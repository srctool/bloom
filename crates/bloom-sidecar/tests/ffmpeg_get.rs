// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `bloom.ffmpeg.get` (FR-17): a pinned build is downloaded in pieces through the host's
//! `http.request`, checked against its SHA-256, unpacked and put into storage, with
//! `bloom.ffmpeg.progress` all along. The host here serves the bytes from memory, with `Range` as
//! a server does; nothing touches the network.

#![allow(clippy::unwrap_used)]

mod common;

use bloom_core::ffmpeg::{Archive, DOWNLOADED, Pin, command_in, file_in};
use bloom_core::sha256;
use common::{Host, ready_with};
use serde_json::{Value, json};

const PROGRESS: &str = "srctool.bloom.ffmpeg.progress";
const URL: &str = "https://github.com/example/ffmpeg-builds/releases/download/v7.1/ffmpeg";
const ASSET: &str = "https://objects.githubusercontent.com/example/asset?sig=1";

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

/// A build "archive": the program itself, long enough for three pieces.
fn program() -> Vec<u8> {
    (0..9 * 1024 * 1024_u32).map(|i| (i % 251) as u8).collect()
}

/// A list with one pin for this machine, for `bytes`, and `hash` as its checksum.
fn pins(hash: &str, archive: Archive) -> &'static [Pin] {
    let hash: &'static str = Box::leak(hash.to_owned().into_boxed_str());
    Box::leak(Box::new([Pin {
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        name: "Example LGPL build",
        version: "7.1",
        url: URL,
        sha256: hash,
        archive,
        ffmpeg: "ffmpeg",
        ffprobe: "",
    }]))
}

async fn device(hash: &str) -> Host {
    ready_with(
        bloom_sidecar::Config::default(),
        Some(pins(hash, Archive::Raw)),
    )
    .await
}

async fn get(host: &mut Host) -> String {
    let started = host.execute("bloom.ffmpeg.get", json!({})).await;
    let result = started.outcome.unwrap();
    assert_matches("FfmpegGetResult", &result);
    result["jobId"].as_str().unwrap().to_owned()
}

/// Waits for the job's last event.
async fn finished(host: &mut Host, job: &str) -> Value {
    let job = job.to_owned();
    host.wait_for(move |p| {
        p["jobId"] == json!(job) && (p["state"] == json!("done") || p["state"] == json!("failed"))
    })
    .await
}

fn progress_of(host: &Host, job: &str) -> Vec<Value> {
    host.events
        .iter()
        .filter(|(topic, payload)| topic == PROGRESS && payload["jobId"] == json!(job))
        .map(|(_, payload)| payload.clone())
        .collect()
}

#[tokio::test]
async fn fr17_get_downloads_in_pieces_verifies_and_installs() {
    let bytes = program();
    let mut host = device(&sha256::hex(&bytes)).await;
    host.files.insert(URL.to_owned(), bytes.clone());
    let job = get(&mut host).await;
    let last = finished(&mut host, &job).await;
    assert_eq!(last["state"], json!("done"), "{last}");
    for each in progress_of(&host, &job) {
        assert_matches("FfmpegProgress", &each);
    }
    // Three pieces of at most 4 MiB, each a range of the one address.
    let ranges: Vec<_> = host
        .requests
        .iter()
        .map(|(url, range)| (url.as_str(), range.as_deref().unwrap_or("")))
        .collect();
    assert_eq!(
        ranges,
        [
            (URL, "bytes=0-4194303"),
            (URL, "bytes=4194304-8388607"),
            (URL, "bytes=8388608-12582911"),
        ]
    );
    // The progress rose to the whole size, then verified, unpacked and finished.
    let events = progress_of(&host, &job);
    let running: Vec<u64> = events
        .iter()
        .filter(|e| e["state"] == json!("running"))
        .map(|e| e["done"].as_u64().unwrap())
        .collect();
    assert_eq!(running.first(), Some(&0));
    assert_eq!(running.last(), Some(&(bytes.len() as u64)));
    assert!(running.windows(2).all(|pair| pair[0] <= pair[1]));
    let states: Vec<&str> = events
        .iter()
        .map(|e| e["state"].as_str().unwrap())
        .collect();
    assert!(
        states.ends_with(&["verifying", "unpacking", "done"]),
        "{states:?}"
    );
    assert!(
        events
            .iter()
            .filter(|e| e["state"] == json!("running"))
            .all(|e| e["total"] == json!(0) || e["total"] == json!(bytes.len()))
    );
    // It is in storage, whole, and nothing of the download is left.
    let installed = file_in(host.storage.path(), DOWNLOADED, "ffmpeg");
    assert_eq!(std::fs::read(installed).unwrap(), bytes);
    let left: Vec<_> = std::fs::read_dir(host.storage.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left, [std::ffi::OsString::from("bin")]);
}

#[tokio::test]
async fn fr17_after_get_the_downloaded_copy_is_the_one_used() {
    let bytes = program();
    let mut host = device(&sha256::hex(&bytes)).await;
    host.files.insert(URL.to_owned(), bytes);
    host.ffmpeg_missing = true;
    host.versions.insert(
        command_in(DOWNLOADED, "ffmpeg"),
        "ffmpeg version 7.1 Copyright\n".to_owned(),
    );
    let before = host.execute("bloom.ffmpeg.status", json!({})).await;
    let before = before.outcome.unwrap();
    assert_eq!(before["found"], json!(false));
    assert_eq!(before["canGet"], json!(true));
    let job = get(&mut host).await;
    finished(&mut host, &job).await;
    let after = host.execute("bloom.ffmpeg.status", json!({})).await;
    let after = after.outcome.unwrap();
    assert_matches("FfmpegStatus", &after);
    assert_eq!(after["source"], json!("downloaded"));
    assert_eq!(after["version"], json!("7.1"));
}

#[tokio::test]
async fn fr17_a_redirect_to_an_allowed_host_is_followed() {
    let bytes = program();
    let mut host = device(&sha256::hex(&bytes)).await;
    host.redirects.insert(URL.to_owned(), ASSET.to_owned());
    host.files.insert(ASSET.to_owned(), bytes);
    let job = get(&mut host).await;
    assert_eq!(finished(&mut host, &job).await["state"], json!("done"));
    assert!(host.requests.iter().any(|(url, _)| url == ASSET));
}

#[tokio::test]
async fn fr17_a_github_release_redirects_to_release_assets_and_is_followed() {
    // github.com sends its release downloads to this host.
    let assets =
        "https://release-assets.githubusercontent.com/github-production-release-asset/1?sig=2";
    let bytes = program();
    let mut host = device(&sha256::hex(&bytes)).await;
    host.redirects.insert(URL.to_owned(), assets.to_owned());
    host.files.insert(assets.to_owned(), bytes);
    let job = get(&mut host).await;
    assert_eq!(finished(&mut host, &job).await["state"], json!("done"));
    assert!(host.requests.iter().any(|(url, _)| url == assets));
}

#[tokio::test]
async fn fr17_a_redirect_to_another_host_is_refused() {
    let mut host = device(&sha256::hex(b"x")).await;
    host.redirects
        .insert(URL.to_owned(), "https://example.com/ffmpeg".to_owned());
    let job = get(&mut host).await;
    let last = finished(&mut host, &job).await;
    assert_eq!(last["state"], json!("failed"));
    assert_eq!(last["error"]["code"], json!("bloom-ffmpeg-failed"));
    assert!(
        last["error"]["message"]
            .as_str()
            .unwrap()
            .contains("example.com")
    );
    assert_eq!(
        host.requests.len(),
        1,
        "nothing was asked of the other host"
    );
}

#[tokio::test]
async fn fr17_a_checksum_mismatch_fails_with_bloom_ffmpeg_failed_and_installs_nothing() {
    let bytes = program();
    let mut host = device(&sha256::hex(b"the build that was pinned")).await;
    host.files.insert(URL.to_owned(), bytes);
    let job = get(&mut host).await;
    let last = finished(&mut host, &job).await;
    assert_eq!(last["state"], json!("failed"), "{last}");
    assert_eq!(last["error"]["code"], json!("bloom-ffmpeg-failed"));
    assert!(
        last["error"]["message"]
            .as_str()
            .unwrap()
            .contains("checksum")
    );
    assert_matches("FfmpegProgress", &last);
    // Neither the program nor the half-finished download is left.
    assert_eq!(std::fs::read_dir(host.storage.path()).unwrap().count(), 0);
    // Asking again is possible once it has failed.
    let again = get(&mut host).await;
    assert_ne!(again, job);
}

#[tokio::test]
async fn fr17_a_missing_file_fails_the_download() {
    let mut host = device(&sha256::hex(b"x")).await;
    let job = get(&mut host).await;
    let last = finished(&mut host, &job).await;
    assert_eq!(last["state"], json!("failed"));
    assert!(last["error"]["message"].as_str().unwrap().contains("404"));
    assert_eq!(std::fs::read_dir(host.storage.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn fr17_get_with_an_empty_list_says_no_build_is_pinned() {
    let mut host = ready_with(bloom_sidecar::Config::default(), Some(&[])).await;
    let reply = host.execute("bloom.ffmpeg.get", json!({})).await;
    let error = reply.outcome.unwrap_err();
    assert_eq!(
        error.data.as_ref().unwrap()["code"],
        json!("bloom-ffmpeg-failed")
    );
    assert!(error.message.contains("pinned"), "{}", error.message);
}

#[tokio::test]
async fn fr17_get_with_the_shipped_list_asks_for_this_machines_pinned_address() {
    // The fake host has no such file, so a machine with a pin fails with a 404 on the pinned
    // address; one without (macOS) is told no build is pinned. Nothing leaves the test.
    let mut host = ready_with(bloom_sidecar::Config::default(), None).await;
    let mine = bloom_core::ffmpeg::pin_for(
        bloom_core::ffmpeg::PINS,
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    match mine {
        None => {
            let reply = host.execute("bloom.ffmpeg.get", json!({})).await;
            let error = reply.outcome.unwrap_err();
            assert!(error.message.contains("pinned"), "{}", error.message);
        }
        Some(pin) => {
            let job = get(&mut host).await;
            let last = finished(&mut host, &job).await;
            assert_eq!(last["state"], json!("failed"), "{last}");
            assert_eq!(last["error"]["code"], json!("bloom-ffmpeg-failed"));
            assert!(last["error"]["message"].as_str().unwrap().contains("404"));
            assert_eq!(
                host.requests.first().map(|(url, _)| url.as_str()),
                Some(pin.url)
            );
        }
    }
}

/// A pin for `archive` bytes whose programs are `build/ffmpeg` and `build/ffprobe`.
fn archive_pins(bytes: &[u8], kind: Archive) -> &'static [Pin] {
    let hash: &'static str = Box::leak(sha256::hex(bytes).into_boxed_str());
    Box::leak(Box::new([Pin {
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        name: "Example LGPL build",
        version: "7.1",
        url: URL,
        sha256: hash,
        archive: kind,
        ffmpeg: "build/ffmpeg",
        ffprobe: "build/ffprobe",
    }]))
}

fn zip_bytes() -> Vec<u8> {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, body) in [
        ("build/ffmpeg", "the ffmpeg"),
        ("build/ffprobe", "the ffprobe"),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn targz_bytes() -> Vec<u8> {
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
        Vec::new(),
        flate2::Compression::fast(),
    ));
    for (name, body) in [
        ("build/ffmpeg", "the ffmpeg"),
        ("build/ffprobe", "the ffprobe"),
    ] {
        let mut header = tar::Header::new_gnu();
        header.set_size(body.len() as u64);
        header.set_cksum();
        tar.append_data(&mut header, name, body.as_bytes()).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

#[tokio::test]
async fn fr17_get_unpacks_zip_and_tar_gz_builds_into_storage() {
    for (bytes, kind) in [(zip_bytes(), Archive::Zip), (targz_bytes(), Archive::TarGz)] {
        let mut host = ready_with(
            bloom_sidecar::Config::default(),
            Some(archive_pins(&bytes, kind)),
        )
        .await;
        host.files.insert(URL.to_owned(), bytes);
        let job = get(&mut host).await;
        assert_eq!(
            finished(&mut host, &job).await["state"],
            json!("done"),
            "{kind:?}"
        );
        let read = |name| std::fs::read(file_in(host.storage.path(), DOWNLOADED, name)).unwrap();
        assert_eq!(read("ffmpeg"), b"the ffmpeg");
        assert_eq!(read("ffprobe"), b"the ffprobe");
        // Only the two programs are kept; the archive and the work folder are gone.
        let kept = std::fs::read_dir(host.storage.path().join("bin"))
            .unwrap()
            .count();
        assert_eq!(kept, 2);
    }
}

#[tokio::test]
async fn fr17_an_archive_that_has_the_wrong_files_fails_without_installing() {
    // The checksum is right, but the archive isn't what the pin says it is.
    let bytes = program();
    let mut host = ready_with(
        bloom_sidecar::Config::default(),
        Some(archive_pins(&bytes, Archive::Zip)),
    )
    .await;
    host.files.insert(URL.to_owned(), bytes);
    let job = get(&mut host).await;
    let last = finished(&mut host, &job).await;
    assert_eq!(last["state"], json!("failed"));
    assert_eq!(last["error"]["code"], json!("bloom-ffmpeg-failed"));
    assert_eq!(std::fs::read_dir(host.storage.path()).unwrap().count(), 0);
}
