// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Writes the small fixtures in `tests/fixtures/media`, which are committed. Run it only to add
//! or change one: `cargo run -p bloom-core --example gen_fixtures`.

use std::error::Error;
use std::io::Cursor;
use std::path::PathBuf;

use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn encode(image: &DynamicImage, format: ImageFormat) -> Result<Vec<u8>> {
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, format)?;
    Ok(bytes.into_inner())
}

/// Adds an APP1 segment with only the EXIF orientation tag after the JPEG's SOI marker.
fn with_orientation(jpeg: &[u8], orientation: u8) -> Vec<u8> {
    let mut exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0".to_vec();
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
    out.extend_from_slice(&(exif.len() as u16 + 2).to_be_bytes());
    out.extend_from_slice(&exif);
    out.extend_from_slice(&jpeg[2..]);
    out
}

/// A second of a 440 Hz tone: 8 kHz, 8-bit mono PCM.
fn wav() -> Vec<u8> {
    const RATE: u32 = 8000;
    let samples: Vec<u8> = (0..RATE)
        .map(|i| {
            let phase = f64::from(i) * 440.0 / f64::from(RATE) * std::f64::consts::TAU;
            (128.0 + 100.0 * phase.sin()) as u8
        })
        .collect();
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(36 + RATE).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    for field in [16_u32, 0x0001_0001, RATE, RATE, 0x0008_0001] {
        out.extend_from_slice(&field.to_le_bytes());
    }
    out.extend_from_slice(b"data");
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&samples);
    out
}

fn main() -> Result {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/media");
    for folder in ["images", "corrupt", "audio"] {
        std::fs::create_dir_all(root.join(folder))?;
    }
    let write = |name: &str, bytes: &[u8]| std::fs::write(root.join(name), bytes);

    let photo = DynamicImage::ImageRgb8(RgbImage::from_fn(192, 128, |x, y| {
        Rgb([x as u8, y as u8 * 2, if x < 96 { 40 } else { 220 }])
    }));
    for (name, format) in [
        ("photo.png", ImageFormat::Png),
        ("photo.jpg", ImageFormat::Jpeg),
        ("photo.gif", ImageFormat::Gif),
        ("photo.webp", ImageFormat::WebP),
        ("photo.bmp", ImageFormat::Bmp),
        ("photo.tiff", ImageFormat::Tiff),
        ("photo.tga", ImageFormat::Tga),
    ] {
        write(&format!("images/{name}"), &encode(&photo, format)?)?;
    }
    let rgba = DynamicImage::ImageRgba8(photo.to_rgba8());
    write("images/photo.ico", &encode(&rgba, ImageFormat::Ico)?)?;
    let alpha = DynamicImage::ImageRgba8(RgbaImage::from_fn(192, 128, |x, _| {
        Rgba([200, 60, 60, x as u8])
    }));
    write("images/alpha.png", &encode(&alpha, ImageFormat::Png)?)?;

    let jpeg = encode(&photo, ImageFormat::Jpeg)?;
    let png = encode(&photo, ImageFormat::Png)?;
    write("images/rotated.jpg", &with_orientation(&jpeg, 6))?;
    write("images/no-extension", &png)?;

    let mut huge = encode(&photo, ImageFormat::Bmp)?;
    huge[18..22].copy_from_slice(&60_000_i32.to_le_bytes());
    huge[22..26].copy_from_slice(&60_000_i32.to_le_bytes());
    write("corrupt/huge-header.bmp", &huge[..1024])?;
    write("corrupt/empty.png", b"")?;
    write("corrupt/not-an-image.jpg", b"not an image\n")?;
    write("corrupt/truncated.jpg", &jpeg[..jpeg.len() / 4])?;
    write("corrupt/truncated.png", &png[..png.len() / 2])?;

    write("audio/tone.wav", &wav())?;
    Ok(())
}
