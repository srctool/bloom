// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! What the info panel reads from a file (FR-10).

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use bloom_core::info;
use bloom_core::walk::MediaKind;
use image::{ImageFormat, RgbImage};

fn image(dir: &tempfile::TempDir, name: &str, format: ImageFormat) -> PathBuf {
    let path = dir.path().join(name);
    RgbImage::new(30, 20)
        .save_with_format(&path, format)
        .unwrap();
    path
}

#[test]
fn fr10_an_image_has_its_size_dates_dimensions_and_format() {
    let dir = tempfile::tempdir().unwrap();
    for (name, format, called) in [
        ("a.png", ImageFormat::Png, "PNG"),
        ("a.jpg", ImageFormat::Jpeg, "JPEG"),
        ("a.gif", ImageFormat::Gif, "GIF"),
        ("a.bmp", ImageFormat::Bmp, "BMP"),
        // The content decides, as it does for thumbnails.
        ("wrong-name.jpg", ImageFormat::Png, "PNG"),
    ] {
        let path = image(&dir, name, format);
        let read = info::read(&path, MediaKind::Image).unwrap();
        assert_eq!(read.dimensions, Some((30, 20)), "{name}");
        assert_eq!(read.format, Some(called), "{name}");
        assert_eq!(read.size, std::fs::metadata(&path).unwrap().len());
        assert!(read.modified.is_some());
    }
}

#[test]
fn fr10_a_rotated_photo_reports_the_dimensions_it_is_shown_with() {
    let dir = tempfile::tempdir().unwrap();
    let path = image(&dir, "a.jpg", ImageFormat::Jpeg);
    let jpeg = std::fs::read(&path).unwrap();
    // An EXIF block saying "turn a quarter clockwise", right after the start of the image.
    let mut exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0".to_vec();
    exif.extend([0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0]);
    exif.extend([0, 0, 0, 0]);
    let mut turned = jpeg[..2].to_vec();
    turned.extend([0xFF, 0xE1]);
    turned.extend(u16::try_from(exif.len() + 2).unwrap().to_be_bytes());
    turned.extend(exif);
    turned.extend(&jpeg[2..]);
    std::fs::write(&path, turned).unwrap();

    let read = info::read(&path, MediaKind::Image).unwrap();
    assert_eq!(read.dimensions, Some((20, 30)));
}

#[test]
fn fr10_what_cannot_be_read_is_left_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("broken.png");
    std::fs::write(&path, b"not a picture").unwrap();
    for kind in [MediaKind::Image, MediaKind::Video, MediaKind::Audio] {
        let read = info::read(&path, kind).unwrap();
        assert_eq!(read.dimensions, None, "{kind:?}");
        assert_eq!(read.format, None, "{kind:?}");
        assert_eq!(read.size, 13);
    }
    assert!(info::read(&dir.path().join("gone.png"), MediaKind::Image).is_err());
}
