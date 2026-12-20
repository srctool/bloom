// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! The committed fixtures in `tests/fixtures/media`: every one is detected (FR-1), every good
//! image has a thumbnail and every broken one fails cleanly (FR-4).

#![allow(clippy::unwrap_used)] // helpers outside #[test] functions

use std::path::PathBuf;

use bloom_core::thumbs::{ThumbSize, make};
use bloom_core::walk::{MediaKind, WalkOptions, walk};

const IMAGES: &[&str] = &[
    "images/alpha.png",
    "images/photo.bmp",
    "images/photo.gif",
    "images/photo.ico",
    "images/photo.jpg",
    "images/photo.png",
    "images/photo.tga",
    "images/photo.tiff",
    "images/photo.webp",
    "images/rotated.jpg",
    "images/no-extension",
];
/// Detected as images by their name, but they can't be decoded.
const BROKEN: &[&str] = &[
    "corrupt/empty.png",
    "corrupt/huge-header.bmp",
    "corrupt/not-an-image.jpg",
    "corrupt/truncated.jpg",
    "corrupt/truncated.png",
];
const AUDIO: &[&str] = &["audio/tone.wav"];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/media")
}

#[test]
fn fr1_every_fixture_is_found_with_its_kind() {
    let root = root();
    let mut got: Vec<(String, MediaKind)> = walk(&root, &WalkOptions::default())
        .unwrap()
        .files
        .into_iter()
        .map(|file| {
            let relative = file.path.strip_prefix(&root).unwrap();
            (relative.to_string_lossy().replace('\\', "/"), file.kind)
        })
        .collect();
    got.sort();
    let mut want: Vec<(String, MediaKind)> = IMAGES
        .iter()
        .chain(BROKEN)
        .map(|name| ((*name).to_owned(), MediaKind::Image))
        .chain(
            AUDIO
                .iter()
                .map(|name| ((*name).to_owned(), MediaKind::Audio)),
        )
        .collect();
    want.sort();
    assert_eq!(got, want);
}

#[test]
fn fr4_every_good_image_fixture_has_a_thumbnail() {
    for name in IMAGES {
        let thumb =
            make(&root().join(name), ThumbSize::XS).unwrap_or_else(|e| panic!("{name}: {e}"));
        let image = image::load_from_memory(&thumb).unwrap();
        let want = if *name == "images/rotated.jpg" {
            (64, 96)
        } else {
            (96, 64)
        };
        assert_eq!((image.width(), image.height()), want, "{name}");
    }
}

#[test]
fn fr4_every_broken_fixture_reports_decode_failed() {
    for name in BROKEN {
        let error = make(&root().join(name), ThumbSize::XS).expect_err(name);
        assert_eq!(error.code(), "bloom-thumb-decode-failed", "{name}");
    }
}
