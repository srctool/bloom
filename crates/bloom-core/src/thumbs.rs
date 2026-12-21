// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Thumbnails of images (FR-4): decode, apply the EXIF orientation, resize, encode lossy WebP.
//! Audio files get their cover art or a waveform (FR-18); video frames come from FFmpeg where the webview can't play the file (M2-9, `crate::video`).
//!
//! Huge images are the memory risk (NFR-5): JPEGs are decoded at 1/2, 1/4 or 1/8 scale, other
//! formats are refused above [`MAX_DECODED_BYTES`], and decodes running at once share a byte budget
//! (an image needing more than all of it is decoded on its own).

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};

use crate::cache::{Cache, CacheKey};
use crate::decode::{self, DecodeError, Format};

mod budget;
mod queue;

pub use budget::DECODE_BUDGET;
use budget::{Budget, Reservation};
pub use queue::{Event, RequestId, ThumbQueue, default_workers};

static DECODES: Budget = Budget::new(DECODE_BUDGET);

/// Largest decoded image held in memory: 100 MP in RGBA, with some room.
pub const MAX_DECODED_BYTES: u64 = 512 * 1024 * 1024;
/// Largest source JPEG, whatever the decode scale: progressive JPEGs buffer every coefficient.
const MAX_JPEG_PIXELS: u64 = 256_000_000;
const WEBP_QUALITY: f32 = 80.0;

/// The five steps of the grid's size slider (the protocol's `size: 1..5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThumbSize {
    XS,
    S,
    M,
    L,
    XL,
}

impl ThumbSize {
    pub const ALL: [Self; 5] = [Self::XS, Self::S, Self::M, Self::L, Self::XL];

    pub fn from_step(step: u8) -> Option<Self> {
        Self::ALL.get(usize::from(step).checked_sub(1)?).copied()
    }

    /// The thumbnail's longer side in pixels. Smaller images aren't scaled up.
    pub fn long_edge(self) -> u32 {
        match self {
            Self::XS => 96,
            Self::S => 160,
            Self::M => 256,
            Self::L => 384,
            Self::XL => 512,
        }
    }
}

/// Why there's no thumbnail. `Clone`, so requests sharing one decode share its error.
#[derive(Debug, Clone, thiserror::Error)]
pub enum ThumbError {
    /// A corrupt, oversized or unsupported image; the tile shows a placeholder.
    #[error("can't decode the image: {reason}")]
    Decode { reason: String },
    /// The file can't be read.
    #[error("can't read the file: {message}")]
    Io { message: String },
}

impl ThumbError {
    /// The error code of the Protocol note. Both cases show the same placeholder tile.
    pub fn code(&self) -> &'static str {
        "bloom-thumb-decode-failed"
    }

    pub fn number(&self) -> i32 {
        -32010
    }

    /// A picture that can't be made, for a reason the caller gives (FFmpeg printed no frame).
    pub fn decode(reason: impl ToString) -> Self {
        Self::Decode {
            reason: reason.to_string(),
        }
    }
}

impl From<io::Error> for ThumbError {
    fn from(error: io::Error) -> Self {
        Self::Io {
            message: error.to_string(),
        }
    }
}

/// The thumbnail from the cache, made and stored if the file is new or has changed.
pub fn cached(cache: &Cache, path: &Path, size: ThumbSize) -> Result<Arc<Vec<u8>>, ThumbError> {
    let meta = std::fs::metadata(path)?;
    let key = CacheKey::new(path, meta.len(), meta.modified().ok(), size as u8);
    cache.get_or_make(&key, || make(path, size))
}

/// Like [`cached`], for a thumbnail that isn't made from the file's own pixels (an audio file's
/// cover or waveform): `make` runs only when the cache has none.
pub fn cached_by(
    cache: &Cache,
    path: &Path,
    size: ThumbSize,
    make: impl FnOnce() -> Result<Vec<u8>, ThumbError>,
) -> Result<Arc<Vec<u8>>, ThumbError> {
    let meta = std::fs::metadata(path)?;
    let key = CacheKey::new(path, meta.len(), meta.modified().ok(), size as u8);
    cache.get_or_make(&key, make)
}

/// The WebP thumbnail of a picture that is already in memory (an audio file's cover art), no
/// longer than `edge` on either side.
pub fn from_picture(bytes: &[u8], edge: u32) -> Result<Vec<u8>, ThumbError> {
    catch_unwind(AssertUnwindSafe(|| {
        let reader = ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(ThumbError::decode)?;
        let mut limits = Limits::default();
        limits.max_alloc = Some(MAX_DECODED_BYTES);
        let mut reader = reader;
        reader.limits(limits);
        let image = reader.decode().map_err(ThumbError::decode)?;
        let thumb = if image.width().max(image.height()) > edge {
            image.thumbnail(edge, edge)
        } else {
            image
        };
        encode(&thumb)
    }))
    .unwrap_or_else(|_| Err(ThumbError::decode("the decoder crashed")))
}

/// A waveform picture of `peaks` (0.0 to 1.0 each, as [`crate::audio::peaks`] gives them): light
/// bars mirrored about the middle on a dark ground, `edge` wide and three quarters as tall.
pub fn waveform(peaks: &[f32], edge: u32) -> Result<Vec<u8>, ThumbError> {
    if peaks.is_empty() {
        return Err(ThumbError::decode("no audio to draw"));
    }
    let (width, height) = (edge.max(8), (edge * 3 / 4).max(6));
    let ground = image::Rgb([32, 36, 43]);
    let bar = image::Rgb([154, 167, 184]);
    let mut picture = image::RgbImage::from_pixel(width, height, ground);
    let middle = height / 2;
    for x in 0..width {
        let at = (x as usize * peaks.len() / width as usize).min(peaks.len() - 1);
        let reach = ((peaks[at].clamp(0.0, 1.0) * (height / 2 - 1) as f32).round() as u32).max(1);
        for y in middle.saturating_sub(reach)..=(middle + reach).min(height - 1) {
            picture.put_pixel(x, y, bar);
        }
    }
    encode(&DynamicImage::ImageRgb8(picture))
}

/// Makes the WebP thumbnail of the image at `path`.
pub fn make(path: &Path, size: ThumbSize) -> Result<Vec<u8>, ThumbError> {
    scaled(path, size.long_edge())
}

/// The image at `path` as a WebP no longer than `edge` on either side, not cached.
pub fn scaled(path: &Path, edge: u32) -> Result<Vec<u8>, ThumbError> {
    scaled_page(path, edge, 0)
}

/// Like [`scaled`], for page `page` of a multi-page TIFF (any other file has only page 0).
pub fn scaled_page(path: &Path, edge: u32, page: u32) -> Result<Vec<u8>, ThumbError> {
    // Decoders can panic on malformed input; one bad file mustn't take the sidecar down.
    catch_unwind(AssertUnwindSafe(|| make_unguarded(path, edge, page)))
        .unwrap_or_else(|_| Err(ThumbError::decode("the decoder crashed")))
}

/// The most bytes the decodes running at once have reserved so far (NFR-5), for tests.
pub fn decode_peak() -> u64 {
    DECODES.peak()
}

impl From<DecodeError> for ThumbError {
    fn from(error: DecodeError) -> Self {
        match error {
            DecodeError::Io(error) => Self::from(error),
            other => Self::decode(other),
        }
    }
}

/// A picture from a format `image` doesn't read (HEIC, PSD, JPEG XL, a later TIFF page): reserve
/// what its decode needs, decode, and shrink.
fn beyond(path: &Path, format: Format, edge: u32, page: u32) -> Result<Vec<u8>, ThumbError> {
    let (width, height) = decode::size(path, format, page)?;
    let needed = u64::from(width) * u64::from(height) * format.bytes_per_pixel();
    if needed > MAX_DECODED_BYTES {
        return Err(ThumbError::decode("the image is too large"));
    }
    let _reserved = DECODES.reserve(needed);
    let decoded = decode::decode(path, format, page)?;
    finish(decoded.image, decoded.orientation, edge)
}

/// A camera RAW file's embedded preview, decoded at a reduced scale like any JPEG.
fn raw(path: &Path, edge: u32) -> Result<Vec<u8>, ThumbError> {
    let preview = decode::raw_preview(path)?;
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(preview.offset))?;
    let (image, orientation, _reserved) = decode_jpeg_from(BufReader::new(file), edge)?;
    // The camera's own record of how it was held beats the preview's, which often has none.
    let orientation = decode::raw_orientation(path).unwrap_or(orientation);
    finish(image, orientation, edge)
}

fn finish(image: DynamicImage, orientation: Orientation, edge: u32) -> Result<Vec<u8>, ThumbError> {
    let mut thumb = if image.width().max(image.height()) > edge {
        image.thumbnail(edge, edge)
    } else {
        image
    };
    // Floating-point pictures (EXR, HDR) come into range at the small size, which is cheap.
    thumb = decode::tone_map(thumb);
    // Rotating the small image is cheap, and the long edge doesn't change.
    thumb.apply_orientation(orientation);
    encode(&thumb)
}

fn make_unguarded(path: &Path, edge: u32, page: u32) -> Result<Vec<u8>, ThumbError> {
    match decode::format(path) {
        Some(Format::Raw) => return raw(path, edge),
        Some(format @ (Format::Heic | Format::Psd | Format::Jxl)) => {
            return beyond(path, format, edge, 0);
        }
        Some(Format::Tiff) if page > 0 => return beyond(path, Format::Tiff, edge, page),
        _ => {}
    }
    // The content decides the format; the extension is only the fallback (TGA has no magic).
    let reader = ImageReader::open(path)?.with_guessed_format()?;
    let _reserved;
    let (image, orientation) = if reader.format() == Some(ImageFormat::Jpeg) {
        let (image, orientation, guard) = decode_jpeg(path, edge)?;
        _reserved = guard;
        (image, orientation)
    } else {
        let mut reader = reader;
        let mut limits = Limits::default();
        limits.max_alloc = Some(MAX_DECODED_BYTES);
        reader.limits(limits);
        let mut decoder = reader.into_decoder().map_err(ThumbError::decode)?;
        if decoder.total_bytes() > MAX_DECODED_BYTES {
            return Err(ThumbError::decode("the image is too large"));
        }
        // The decoded pixels, and about as much again for the copies made from them.
        _reserved = DECODES.reserve(decoder.total_bytes() * 2);
        let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
        let image = DynamicImage::from_decoder(decoder).map_err(ThumbError::decode)?;
        (image, orientation)
    };

    finish(image, orientation, edge)
}

type Decoded = (DynamicImage, Orientation, Reservation<'static>);

fn decode_jpeg(path: &Path, edge: u32) -> Result<Decoded, ThumbError> {
    decode_jpeg_from(BufReader::new(File::open(path)?), edge)
}

fn decode_jpeg_from(reader: impl Read, edge: u32) -> Result<Decoded, ThumbError> {
    let mut decoder = jpeg_decoder::Decoder::new(reader);
    decoder.read_info().map_err(ThumbError::decode)?;
    let source = decoder
        .info()
        .ok_or_else(|| ThumbError::decode("no JPEG header"))?;
    let pixels = u64::from(source.width) * u64::from(source.height);
    if pixels > MAX_JPEG_PIXELS {
        return Err(ThumbError::decode("the image is too large"));
    }
    // Picks the smallest scale whose longer side still covers the thumbnail.
    let wanted = u16::try_from(edge).unwrap_or(u16::MAX);
    let (width, height) = decoder.scale(wanted, wanted).map_err(ThumbError::decode)?;
    // Component planes, the output and our copy at the reduced size; a progressive JPEG also
    // keeps two bytes for every sample of the full image.
    let mut needed = u64::from(width) * u64::from(height) * 3 * 3;
    if source.coding_process == jpeg_decoder::CodingProcess::DctProgressive {
        needed += pixels * 6;
    }
    let reserved = DECODES.reserve(needed);
    let orientation = decoder
        .exif_data()
        .and_then(Orientation::from_exif_chunk)
        .unwrap_or(Orientation::NoTransforms);
    let bytes = decoder.decode().map_err(ThumbError::decode)?;
    let info = decoder
        .info()
        .ok_or_else(|| ThumbError::decode("no JPEG header"))?;
    let (width, height) = (u32::from(info.width), u32::from(info.height));

    use jpeg_decoder::PixelFormat;
    let image = match info.pixel_format {
        PixelFormat::L8 => {
            image::GrayImage::from_raw(width, height, bytes).map(DynamicImage::ImageLuma8)
        }
        PixelFormat::L16 => {
            // Big-endian samples; a thumbnail only needs the high byte.
            let high = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|sample| sample[0])
                .collect();
            image::GrayImage::from_raw(width, height, high).map(DynamicImage::ImageLuma8)
        }
        PixelFormat::RGB24 => {
            image::RgbImage::from_raw(width, height, bytes).map(DynamicImage::ImageRgb8)
        }
        PixelFormat::CMYK32 => {
            // The decoder returns inverted CMYK (255 = no ink), as Adobe writes it.
            let rgb = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| {
                    let black = u16::from(p[3]);
                    [p[0], p[1], p[2]].map(|c| (u16::from(c) * black / 255) as u8)
                })
                .collect();
            image::RgbImage::from_raw(width, height, rgb).map(DynamicImage::ImageRgb8)
        }
    }
    .ok_or_else(|| ThumbError::decode("the pixel data is short"))?;
    Ok((image, orientation, reserved))
}

fn encode(image: &DynamicImage) -> Result<Vec<u8>, ThumbError> {
    let (width, height) = (image.width(), image.height());
    let encoded = if image.color().has_alpha() {
        let pixels = image.to_rgba8();
        webp::Encoder::from_rgba(&pixels, width, height)
            .encode_simple(false, WEBP_QUALITY)
            .map(|memory| memory.to_vec())
    } else {
        let pixels = image.to_rgb8();
        webp::Encoder::from_rgb(&pixels, width, height)
            .encode_simple(false, WEBP_QUALITY)
            .map(|memory| memory.to_vec())
    };
    encoded.map_err(|error| ThumbError::decode(format!("WebP encoding failed: {error:?}")))
}
