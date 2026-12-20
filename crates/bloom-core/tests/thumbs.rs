// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Thumbnail tests: the Development note's "Thumbnails" row (every format, EXIF rotation,
//! 100 MP images, corrupt files). Images are generated here; CC0 fixtures come in M0-5.

#![allow(clippy::unwrap_used)] // helpers outside #[test] functions

use std::io::Cursor;
use std::path::PathBuf;

use bloom_core::thumbs::{ThumbError, ThumbSize, make};
use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};

const RED: [u8; 3] = [220, 20, 20];
const BLUE: [u8; 3] = [20, 20, 220];

fn file(dir: &tempfile::TempDir, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn encode(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, format).unwrap();
    bytes.into_inner()
}

/// Left half red, right half blue.
fn two_halves(width: u32, height: u32) -> DynamicImage {
    DynamicImage::ImageRgb8(RgbImage::from_fn(width, height, |x, _| {
        Rgb(if x < width / 2 { RED } else { BLUE })
    }))
}

fn decode_webp(bytes: &[u8]) -> RgbaImage {
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WEBP");
    assert_eq!(&bytes[12..16], b"VP8 ", "lossy, or lossy with alpha (VP8X)");
    image::load_from_memory_with_format(bytes, ImageFormat::WebP)
        .unwrap()
        .to_rgba8()
}

fn is_near(pixel: &Rgba<u8>, colour: [u8; 3]) -> bool {
    pixel.0[..3]
        .iter()
        .zip(colour)
        .all(|(a, b)| a.abs_diff(b) < 60)
}

#[test]
fn fr4_every_format_gives_a_webp_thumbnail() {
    let dir = tempfile::tempdir().unwrap();
    let source = two_halves(200, 100);
    for (name, format) in [
        ("a.png", ImageFormat::Png),
        ("a.jpg", ImageFormat::Jpeg),
        ("a.gif", ImageFormat::Gif),
        ("a.webp", ImageFormat::WebP),
        ("a.bmp", ImageFormat::Bmp),
        ("a.ico", ImageFormat::Ico),
        ("a.tiff", ImageFormat::Tiff),
        ("a.tga", ImageFormat::Tga),
    ] {
        // ICO holds at most 256 × 256 and wants an alpha channel.
        let source = DynamicImage::ImageRgba8(source.to_rgba8());
        let source = if format == ImageFormat::Jpeg {
            DynamicImage::ImageRgb8(source.to_rgb8())
        } else {
            source
        };
        let path = file(&dir, name, &encode(&source, format));
        let thumb = make(&path, ThumbSize::XS).unwrap_or_else(|e| panic!("{name}: {e}"));
        let image = image::load_from_memory(&thumb).unwrap().to_rgba8();
        assert_eq!(image.dimensions(), (96, 48), "{name}");
        assert!(is_near(image.get_pixel(10, 24), RED), "{name}");
        assert!(is_near(image.get_pixel(85, 24), BLUE), "{name}");
    }
}

#[test]
fn fr4_five_sizes_by_long_edge() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(
        &dir,
        "wide.png",
        &encode(&two_halves(1200, 600), ImageFormat::Png),
    );
    let tall = file(
        &dir,
        "tall.jpg",
        &encode(&two_halves(600, 1200), ImageFormat::Jpeg),
    );
    let sizes: Vec<u32> = ThumbSize::ALL.iter().map(|s| s.long_edge()).collect();
    assert_eq!(sizes, [96, 160, 256, 384, 512]);
    for (step, size) in (1..=5).zip(ThumbSize::ALL) {
        assert_eq!(
            ThumbSize::from_step(step),
            Some(size),
            "the protocol's `size: 1..5`"
        );
        let edge = size.long_edge();
        assert_eq!(
            decode_webp(&make(&path, size).unwrap()).dimensions(),
            (edge, edge / 2)
        );
        assert_eq!(
            decode_webp(&make(&tall, size).unwrap()).dimensions(),
            (edge / 2, edge)
        );
    }
    assert_eq!(ThumbSize::from_step(0), None);
    assert_eq!(ThumbSize::from_step(6), None);
}

#[test]
fn fr4_small_images_are_not_upscaled_and_thin_ones_keep_a_pixel() {
    let dir = tempfile::tempdir().unwrap();
    let small = file(
        &dir,
        "s.png",
        &encode(&two_halves(40, 20), ImageFormat::Png),
    );
    assert_eq!(
        decode_webp(&make(&small, ThumbSize::XL).unwrap()).dimensions(),
        (40, 20)
    );
    let thin = file(
        &dir,
        "t.png",
        &encode(&two_halves(4000, 2), ImageFormat::Png),
    );
    assert_eq!(
        decode_webp(&make(&thin, ThumbSize::XS).unwrap()).dimensions(),
        (96, 1)
    );
}

#[test]
fn fr4_transparency_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let source = DynamicImage::ImageRgba8(RgbaImage::from_fn(200, 200, |x, _| {
        Rgba([220, 20, 20, if x < 100 { 0 } else { 255 }])
    }));
    let path = file(&dir, "alpha.png", &encode(&source, ImageFormat::Png));
    let thumb = make(&path, ThumbSize::XS).unwrap();
    let image = image::load_from_memory(&thumb).unwrap().to_rgba8();
    assert!(image.get_pixel(10, 48).0[3] < 20);
    assert!(image.get_pixel(85, 48).0[3] > 235);
}

#[test]
fn fr4_format_comes_from_the_content_not_the_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(
        &dir,
        "really-a-png.jpg",
        &encode(&two_halves(200, 100), ImageFormat::Png),
    );
    assert_eq!(
        decode_webp(&make(&path, ThumbSize::XS).unwrap()).dimensions(),
        (96, 48)
    );
}

/// An APP1 segment holding only the EXIF orientation tag, placed after the JPEG's SOI marker.
fn with_orientation(jpeg: &[u8], orientation: u8) -> Vec<u8> {
    let mut exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0".to_vec();
    // Tag 0x0112 (Orientation), type SHORT, count 1, value, then no next IFD.
    exif.extend_from_slice(&[
        0x12,
        0x01,
        3,
        0,
        1,
        0,
        0,
        0,
        orientation,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
    ]);
    let mut out = jpeg[..2].to_vec();
    out.extend_from_slice(&[0xff, 0xe1]);
    out.extend_from_slice(&u16::try_from(exif.len() + 2).unwrap().to_be_bytes());
    out.extend_from_slice(&exif);
    out.extend_from_slice(&jpeg[2..]);
    out
}

#[test]
fn fr4_exif_orientation_is_applied() {
    let dir = tempfile::tempdir().unwrap();
    let jpeg = encode(&two_halves(400, 200), ImageFormat::Jpeg);
    // (orientation, thumbnail size, a point that must be red, a point that must be blue)
    let table = [
        (1, (96, 48), (10, 24), (85, 24)),
        (2, (96, 48), (85, 24), (10, 24)),
        (3, (96, 48), (85, 24), (10, 24)),
        (6, (48, 96), (24, 10), (24, 85)),
        (8, (48, 96), (24, 85), (24, 10)),
    ];
    for (orientation, size, red, blue) in table {
        let path = file(&dir, "o.jpg", &with_orientation(&jpeg, orientation));
        let image = decode_webp(&make(&path, ThumbSize::XS).unwrap());
        assert_eq!(image.dimensions(), size, "orientation {orientation}");
        assert!(
            is_near(image.get_pixel(red.0, red.1), RED),
            "orientation {orientation}"
        );
        assert!(
            is_near(image.get_pixel(blue.0, blue.1), BLUE),
            "orientation {orientation}"
        );
    }
}

#[test]
fn fr4_grayscale_jpeg_works_and_100_megapixels_fit() {
    let dir = tempfile::tempdir().unwrap();
    let huge = DynamicImage::ImageLuma8(image::GrayImage::from_fn(10_000, 10_000, |x, _| {
        image::Luma([if x < 5_000 { 40 } else { 200 }])
    }));
    let path = file(&dir, "huge.jpg", &encode(&huge, ImageFormat::Jpeg));
    drop(huge);
    let image = decode_webp(&make(&path, ThumbSize::XL).unwrap());
    assert_eq!(image.dimensions(), (512, 512));
    assert!(image.get_pixel(100, 256).0[0] < 80);
    assert!(image.get_pixel(400, 256).0[0] > 160);
}

#[test]
fn fr4_corrupt_or_unsupported_files_report_decode_failed() {
    let dir = tempfile::tempdir().unwrap();
    let png = encode(&two_halves(200, 100), ImageFormat::Png);
    let jpeg = encode(&two_halves(200, 100), ImageFormat::Jpeg);
    // A BMP header claiming 60,000 × 60,000 pixels: refused before anything is allocated.
    let mut bomb = encode(&two_halves(2, 2), ImageFormat::Bmp);
    bomb[18..22].copy_from_slice(&60_000_i32.to_le_bytes());
    bomb[22..26].copy_from_slice(&60_000_i32.to_le_bytes());
    for (name, bytes) in [
        ("empty.png", &b""[..]),
        ("text.jpg", b"not an image at all"),
        ("truncated.png", &png[..png.len() / 2]),
        ("headless.jpg", &jpeg[..20]),
        ("bomb.bmp", &bomb),
        ("vector.svg", b"<svg xmlns='http://www.w3.org/2000/svg'/>"),
    ] {
        let path = file(&dir, name, bytes);
        let error = make(&path, ThumbSize::S).expect_err(name);
        assert!(
            matches!(error, ThumbError::Decode { .. }),
            "{name}: {error}"
        );
        assert_eq!(error.code(), "bloom-thumb-decode-failed");
        assert_eq!(error.number(), -32010);
    }
}

#[test]
fn fr4_a_missing_file_is_an_io_error() {
    let dir = tempfile::tempdir().unwrap();
    let error = make(&dir.path().join("gone.png"), ThumbSize::S).unwrap_err();
    assert!(matches!(error, ThumbError::Io { .. }), "{error}");
}
