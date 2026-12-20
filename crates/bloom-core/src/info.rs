// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! What the info panel shows about a file (FR-10), read from the file when it's asked for. A
//! video's dimensions and length come from the player; its codec needs FFmpeg (M2).

use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::time::SystemTime;

use image::metadata::Orientation;
use image::{ImageDecoder, ImageFormat, ImageReader};

use crate::walk::MediaKind;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInfo {
    pub size: u64,
    /// Not every file system keeps it.
    pub created: Option<SystemTime>,
    pub modified: Option<SystemTime>,
    /// Width and height as shown, after any rotation.
    pub dimensions: Option<(u32, u32)>,
    /// The image format's name, found from the content.
    pub format: Option<&'static str>,
}

pub fn read(path: &Path, kind: MediaKind) -> io::Result<FileInfo> {
    let meta = std::fs::metadata(path)?;
    // Decoders can panic on malformed input; one bad file mustn't take the sidecar down.
    let picture = (kind == MediaKind::Image)
        .then(|| catch_unwind(AssertUnwindSafe(|| header(path))).unwrap_or(None))
        .flatten();
    Ok(FileInfo {
        size: meta.len(),
        created: meta.created().ok(),
        modified: meta.modified().ok(),
        dimensions: picture.map(|(dimensions, _)| dimensions),
        format: picture.and_then(|(_, format)| name(format)),
    })
}

/// Reads only what's needed to know the picture's size, not its pixels.
fn header(path: &Path) -> Option<((u32, u32), ImageFormat)> {
    let reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let format = reader.format()?;
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    let dimensions = match decoder.orientation().unwrap_or(Orientation::NoTransforms) {
        Orientation::Rotate90
        | Orientation::Rotate270
        | Orientation::Rotate90FlipH
        | Orientation::Rotate270FlipH => (height, width),
        _ => (width, height),
    };
    Some((dimensions, format))
}

fn name(format: ImageFormat) -> Option<&'static str> {
    Some(match format {
        ImageFormat::Png => "PNG",
        ImageFormat::Jpeg => "JPEG",
        ImageFormat::Gif => "GIF",
        ImageFormat::WebP => "WebP",
        ImageFormat::Bmp => "BMP",
        ImageFormat::Ico => "ICO",
        ImageFormat::Tiff => "TIFF",
        ImageFormat::Tga => "TGA",
        _ => return None,
    })
}
