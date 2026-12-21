// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Images the webview can't show (FR-20): HEIC, RAW, multi-page TIFF, PSD, JPEG XL, and the
//! floating-point EXR and HDR. One decoder per format, all in Rust; FFmpeg is only the sidecar's
//! fallback and is not used here.
//!
//! - **HEIC / HEIF**: `zune-heic`, with its own HEVC decoder. It applies rotation and mirroring.
//! - **RAW** (CR2, CR3, NEF, ARW, DNG, RAF, ORF, RW2, …): the camera's own full-size JPEG preview,
//!   found by scanning the file for embedded JPEGs and taking the largest. A full decode of the
//!   sensor data has no crate under the licence list (`rawloader` and `rawler` are LGPL), so a RAW
//!   file with no usable preview has no picture.
//! - **TIFF**: page 0 is `image`'s; further pages come from `tiff` directly.
//! - **PSD**: the flattened composite Photoshop saves, by `psd`.
//! - **JPEG XL**: `jxl-oxide`, asked for sRGB.
//! - **EXR, HDR**: decoded by `image`; [`tone_map`] brings the floating-point result into range.
//!
//! BMP, ICO and TGA are `image`'s own and need nothing here. Memory is the caller's to bound
//! ([`Format::bytes_per_pixel`] says what a decode costs, [`size`] what it will need).

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use image::metadata::Orientation;
use image::{DynamicImage, GrayAlphaImage, GrayImage, RgbImage, RgbaImage};

/// Largest file read into memory to decode (a PSD or a HEIC): bigger ones are refused.
pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// A format this module decodes or helps with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Heic,
    Raw,
    Tiff,
    Psd,
    Jxl,
    Exr,
    Hdr,
}

const HEIC: &[&str] = &["heic", "heif", "hif"];
const RAW: &[&str] = &[
    "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "raf", "orf", "rw2", "dng", "pef",
    "srw", "x3f", "3fr", "erf", "kdc", "mrw", "iiq",
];

/// The format a file name says, or `None` for one `image` reads by itself or isn't an image.
#[must_use]
pub fn format(path: &Path) -> Option<Format> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    let is = |list: &[&str]| list.contains(&extension.as_str());
    Some(match extension.as_str() {
        _ if is(HEIC) => Format::Heic,
        _ if is(RAW) => Format::Raw,
        "tif" | "tiff" => Format::Tiff,
        "psd" | "psb" => Format::Psd,
        "jxl" => Format::Jxl,
        "exr" => Format::Exr,
        "hdr" => Format::Hdr,
        _ => return None,
    })
}

/// Whether a webview shows this file by itself (an `<img>` takes it): everything else goes
/// through [`crate::thumbs::scaled`] before the viewer gets it.
#[must_use]
pub fn webview_shows(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            [
                "jpg", "jpeg", "png", "gif", "webp", "bmp", "avif", "svg", "ico", "cur", "jfif",
                "jpe",
            ]
            .contains(&extension.to_ascii_lowercase().as_str())
        })
}

impl Format {
    /// Bytes one pixel costs while the image is decoded, with the copies made from it: what the
    /// caller reserves from the decode budget (NFR-5) before it starts.
    #[must_use]
    pub fn bytes_per_pixel(self) -> u64 {
        match self {
            // 8-bit RGBA out, 16-bit planes and the tone/colour copies inside.
            Self::Heic => 16,
            // The preview JPEG is reserved by the JPEG decoder's own estimate.
            Self::Raw => 0,
            // 16-bit RGBA at most, read and converted.
            Self::Tiff => 16,
            // Channel planes, the interleaved composite and the copy.
            Self::Psd => 12,
            // f32 RGBA planes and the rendered buffer.
            Self::Jxl => 32,
            // f32 RGBA, and the copy the thumbnail is made from.
            Self::Exr => 32,
            Self::Hdr => 24,
        }
    }
}

/// Why a file has no picture. All of them show the tile's placeholder.
#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("{0}")]
    Unsupported(String),
    #[error("{0}")]
    Corrupt(String),
    #[error("the file can't be read: {0}")]
    Io(#[from] io::Error),
    #[error("the file is too large to decode")]
    TooLarge,
}

fn corrupt(error: impl ToString) -> DecodeError {
    DecodeError::Corrupt(error.to_string())
}

fn read_all(path: &Path) -> Result<Vec<u8>, DecodeError> {
    let file = File::open(path)?;
    if file.metadata()?.len() > MAX_FILE_BYTES {
        return Err(DecodeError::TooLarge);
    }
    let mut bytes = Vec::new();
    BufReader::new(file).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// A decoded picture and the orientation its metadata asks for (not yet applied).
pub struct Decoded {
    pub image: DynamicImage,
    pub orientation: Orientation,
}

fn upright(image: DynamicImage) -> Decoded {
    Decoded {
        image,
        orientation: Orientation::NoTransforms,
    }
}

/// The picture's size from the file's header, without decoding it. `Format::Raw` has none here:
/// its preview is sized by [`raw_preview`].
pub fn size(path: &Path, format: Format, page: u32) -> Result<(u32, u32), DecodeError> {
    match format {
        Format::Heic => {
            let bytes = read_all(path)?;
            let mut decoder =
                zune_heic::HeifDecoder::new(zune_heic::zune_core::bytestream::ZCursor::new(&bytes));
            decoder.decode_headers().map_err(corrupt)?;
            dimensions(decoder.width(), decoder.height())
        }
        Format::Tiff => {
            let mut decoder =
                tiff::decoder::Decoder::new(BufReader::new(File::open(path)?)).map_err(corrupt)?;
            decoder.seek_to_image(page as usize).map_err(corrupt)?;
            decoder.dimensions().map_err(corrupt)
        }
        Format::Psd => {
            let mut header = [0_u8; 22];
            File::open(path)?.read_exact(&mut header)?;
            if &header[..4] != b"8BPS" {
                return Err(corrupt("not a Photoshop file"));
            }
            let height = u32::from_be_bytes([header[14], header[15], header[16], header[17]]);
            let width = u32::from_be_bytes([header[18], header[19], header[20], header[21]]);
            Ok((width, height))
        }
        Format::Jxl => {
            let image = jxl_oxide::JxlImage::builder().open(path).map_err(corrupt)?;
            Ok((image.width(), image.height()))
        }
        Format::Exr | Format::Hdr => {
            let (width, height) = image::ImageReader::open(path)?
                .with_guessed_format()?
                .into_dimensions()
                .map_err(corrupt)?;
            Ok((width, height))
        }
        Format::Raw => Err(DecodeError::Unsupported(
            "a RAW file is sized by its preview".into(),
        )),
    }
}

fn dimensions(width: Option<usize>, height: Option<usize>) -> Result<(u32, u32), DecodeError> {
    let to = |side: Option<usize>| {
        side.and_then(|side| u32::try_from(side).ok())
            .ok_or_else(|| corrupt("the image has no size"))
    };
    Ok((to(width)?, to(height)?))
}

/// How many pages a file has: the images of a TIFF; one for every other format.
#[must_use]
pub fn pages(path: &Path) -> u32 {
    if format(path) != Some(Format::Tiff) {
        return 1;
    }
    let Ok(file) = File::open(path) else { return 1 };
    let Ok(mut decoder) = tiff::decoder::Decoder::new(BufReader::new(file)) else {
        return 1;
    };
    let mut count = 1_u32;
    // A file with a loop in its directory chain, or millions of pages, mustn't hang the count.
    while count < MAX_PAGES && decoder.more_images() {
        if decoder.next_image().is_err() {
            break;
        }
        count += 1;
    }
    count
}

/// The most pages counted in one file.
pub const MAX_PAGES: u32 = 10_000;

/// Decodes `page` of a HEIC, PSD, JPEG XL or TIFF file (a TIFF's page 0 is better left to
/// `image`, which also reads its orientation; this is the only way to reach the others).
pub fn decode(path: &Path, format: Format, page: u32) -> Result<Decoded, DecodeError> {
    match format {
        Format::Heic => heic(path),
        Format::Psd => psd(path),
        Format::Jxl => jxl(path),
        Format::Tiff => tiff_page(path, page),
        Format::Raw | Format::Exr | Format::Hdr => Err(DecodeError::Unsupported(
            "this format is decoded elsewhere".into(),
        )),
    }
}

fn heic(path: &Path) -> Result<Decoded, DecodeError> {
    use zune_heic::zune_core::bytestream::ZCursor;
    use zune_heic::zune_core::colorspace::ColorSpace;
    use zune_heic::zune_core::options::DecoderOptions;

    let bytes = read_all(path)?;
    // The software decoder everywhere, so a picture looks the same on every OS.
    let options = DecoderOptions::default()
        .hvec_set_use_videotoolbox(false)
        .set_max_width(16_384)
        .set_max_height(16_384);
    let mut decoder = zune_heic::HeifDecoder::new_with_options(ZCursor::new(&bytes), options);
    let pixels = decoder.decode().map_err(corrupt)?;
    let (width, height) = dimensions(decoder.width(), decoder.height())?;
    let space = decoder
        .colorspace()
        .ok_or_else(|| corrupt("no colour space"))?;
    let wrong = || corrupt("the pixel data is short");
    let image = match space {
        ColorSpace::RGB => RgbImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgb8),
        ColorSpace::RGBA => {
            RgbaImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgba8)
        }
        ColorSpace::Luma => {
            GrayImage::from_raw(width, height, pixels).map(DynamicImage::ImageLuma8)
        }
        ColorSpace::LumaA => {
            GrayAlphaImage::from_raw(width, height, pixels).map(DynamicImage::ImageLumaA8)
        }
        other => {
            return Err(DecodeError::Unsupported(format!(
                "HEIC colour space {other:?} isn't supported"
            )));
        }
    };
    Ok(upright(image.ok_or_else(wrong)?))
}

fn psd(path: &Path) -> Result<Decoded, DecodeError> {
    let bytes = read_all(path)?;
    let file = psd::Psd::from_bytes(&bytes).map_err(corrupt)?;
    let (width, height) = (file.width(), file.height());
    let image = RgbaImage::from_raw(width, height, file.rgba())
        .ok_or_else(|| corrupt("the composite is short"))?;
    Ok(upright(DynamicImage::ImageRgba8(image)))
}

fn jxl(path: &Path) -> Result<Decoded, DecodeError> {
    use jxl_oxide::{EnumColourEncoding, JxlImage, PixelFormat, RenderingIntent};

    let mut image = JxlImage::builder().open(path).map_err(corrupt)?;
    image.request_color_encoding(EnumColourEncoding::srgb(RenderingIntent::Relative));
    let format = image.pixel_format();
    let frame = image.render_frame(0).map_err(corrupt)?;
    let planes = frame.image_all_channels();
    let (width, height, channels) = (
        u32::try_from(planes.width()).map_err(corrupt)?,
        u32::try_from(planes.height()).map_err(corrupt)?,
        planes.channels(),
    );
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let samples = planes.buf();
    let wrong = || corrupt("the rendered pixels are short");
    let picture = match (format, channels) {
        (PixelFormat::Gray, 1) => {
            GrayImage::from_raw(width, height, samples.iter().map(|v| byte(*v)).collect())
                .map(DynamicImage::ImageLuma8)
        }
        (PixelFormat::Graya, 2) => {
            GrayAlphaImage::from_raw(width, height, samples.iter().map(|v| byte(*v)).collect())
                .map(DynamicImage::ImageLumaA8)
        }
        (PixelFormat::Rgb, 3) => {
            RgbImage::from_raw(width, height, samples.iter().map(|v| byte(*v)).collect())
                .map(DynamicImage::ImageRgb8)
        }
        (PixelFormat::Rgba, 4) => {
            RgbaImage::from_raw(width, height, samples.iter().map(|v| byte(*v)).collect())
                .map(DynamicImage::ImageRgba8)
        }
        _ => {
            return Err(DecodeError::Unsupported(
                "this JPEG XL colour layout isn't supported".into(),
            ));
        }
    };
    Ok(upright(picture.ok_or_else(wrong)?))
}

fn tiff_page(path: &Path, page: u32) -> Result<Decoded, DecodeError> {
    use tiff::ColorType;
    use tiff::decoder::DecodingResult;

    let mut decoder =
        tiff::decoder::Decoder::new(BufReader::new(File::open(path)?)).map_err(corrupt)?;
    decoder.seek_to_image(page as usize).map_err(corrupt)?;
    let (width, height) = decoder.dimensions().map_err(corrupt)?;
    let color = decoder.colortype().map_err(corrupt)?;
    let data = decoder.read_image().map_err(corrupt)?;
    // Sixteen bits keep their top byte: a thumbnail doesn't need the rest.
    let bytes: Vec<u8> = match data {
        DecodingResult::U8(bytes) => bytes,
        DecodingResult::U16(words) => words.iter().map(|word| (word >> 8) as u8).collect(),
        _ => {
            return Err(DecodeError::Unsupported(
                "this TIFF sample format isn't supported".into(),
            ));
        }
    };
    let wrong = || corrupt("the page's pixel data is short");
    let image = match color {
        ColorType::Gray(_) => {
            GrayImage::from_raw(width, height, bytes).map(DynamicImage::ImageLuma8)
        }
        ColorType::GrayA(_) => {
            GrayAlphaImage::from_raw(width, height, bytes).map(DynamicImage::ImageLumaA8)
        }
        ColorType::RGB(_) => RgbImage::from_raw(width, height, bytes).map(DynamicImage::ImageRgb8),
        ColorType::RGBA(_) => {
            RgbaImage::from_raw(width, height, bytes).map(DynamicImage::ImageRgba8)
        }
        ColorType::CMYK(_) => {
            let rgb = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| {
                    let key = u16::from(p[3]);
                    [p[0], p[1], p[2]].map(|ink| (u16::from(255 - ink) * (255 - key) / 255) as u8)
                })
                .collect();
            RgbImage::from_raw(width, height, rgb).map(DynamicImage::ImageRgb8)
        }
        other => {
            return Err(DecodeError::Unsupported(format!(
                "TIFF colour type {other:?} isn't supported on this page"
            )));
        }
    };
    Ok(upright(image.ok_or_else(wrong)?))
}

/// A camera RAW file's embedded JPEG: where it starts in the file and how big it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preview {
    pub offset: u64,
    pub width: u32,
    pub height: u32,
}

/// Most embedded JPEGs looked at in one file.
const MAX_CANDIDATES: usize = 256;
/// What is read to learn a candidate's size: a JPEG's header comes first.
const HEADER_WINDOW: u64 = 1024 * 1024;

/// Finds the biggest JPEG inside a RAW file: cameras store a full-size preview, a smaller one and
/// a thumbnail, all as plain JPEGs. The sensor data is never read.
pub fn raw_preview(path: &Path) -> Result<Preview, DecodeError> {
    let mut file = File::open(path)?;
    let mut candidates = Vec::new();
    let mut buffer = vec![0_u8; 1024 * 1024];
    let (mut base, mut carried) = (0_u64, 0_usize);
    loop {
        let read = file.read(&mut buffer[carried..])?;
        if read == 0 {
            break;
        }
        let end = carried + read;
        let mut at = 0;
        while at + 4 <= end {
            // SOI and the marker that must follow it: APPn, DQT, DHT, COM.
            if buffer[at] == 0xFF
                && buffer[at + 1] == 0xD8
                && buffer[at + 2] == 0xFF
                && matches!(buffer[at + 3], 0xE0..=0xEF | 0xDB | 0xC4 | 0xFE)
            {
                candidates.push(base + at as u64);
                if candidates.len() >= MAX_CANDIDATES {
                    break;
                }
            }
            at += 1;
        }
        if candidates.len() >= MAX_CANDIDATES {
            break;
        }
        // The last bytes may begin a marker that the next read finishes.
        carried = 3.min(end);
        buffer.copy_within(end - carried..end, 0);
        base += (end - carried) as u64;
    }
    let mut best: Option<Preview> = None;
    for offset in candidates {
        file.seek(SeekFrom::Start(offset))?;
        let mut decoder =
            jpeg_decoder::Decoder::new(BufReader::new((&mut file).take(HEADER_WINDOW)));
        if decoder.read_info().is_err() {
            continue;
        }
        let Some(info) = decoder.info() else { continue };
        let found = Preview {
            offset,
            width: u32::from(info.width),
            height: u32::from(info.height),
        };
        let area = |p: Preview| u64::from(p.width) * u64::from(p.height);
        if best.is_none_or(|current| area(found) > area(current)) {
            best = Some(found);
        }
    }
    best.ok_or_else(|| DecodeError::Unsupported("the RAW file has no JPEG preview".into()))
}

/// The orientation a TIFF-based RAW file (CR2, NEF, ARW, DNG, ORF, RW2, PEF) records in its first
/// directory; `None` for a file that isn't TIFF-based (CR3, RAF) or says nothing.
#[must_use]
pub fn raw_orientation(path: &Path) -> Option<Orientation> {
    let mut file = File::open(path).ok()?;
    let mut head = [0_u8; 8];
    file.read_exact(&mut head).ok()?;
    let little = match &head[..4] {
        b"II*\0" => true,
        b"MM\0*" => false,
        // Olympus and Panasonic have their own magic after the byte order.
        [b'I', b'I', _, _] => true,
        [b'M', b'M', _, _] => false,
        _ => return None,
    };
    let word = |bytes: [u8; 2]| {
        if little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        }
    };
    let long = |bytes: [u8; 4]| {
        if little {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        }
    };
    let first = long([head[4], head[5], head[6], head[7]]);
    file.seek(SeekFrom::Start(u64::from(first))).ok()?;
    let mut count = [0_u8; 2];
    file.read_exact(&mut count).ok()?;
    for _ in 0..word(count).min(512) {
        let mut entry = [0_u8; 12];
        file.read_exact(&mut entry).ok()?;
        if word([entry[0], entry[1]]) == 0x0112 {
            let value = u8::try_from(word([entry[8], entry[9]])).ok()?;
            return Orientation::from_exif(value);
        }
    }
    None
}

/// Brings a floating-point picture (EXR, HDR) into the range a screen shows: bright values are
/// rolled off instead of clipped, and the result is gamma-encoded. A picture that is not
/// floating-point is returned as it is.
#[must_use]
pub fn tone_map(image: DynamicImage) -> DynamicImage {
    let alpha = image.color().has_alpha();
    let (width, height) = (image.width(), image.height());
    let rgba = match image {
        DynamicImage::ImageRgb32F(_) | DynamicImage::ImageRgba32F(_) => image.to_rgba32f(),
        other => return other,
    };
    // The white point is the 99.5th percentile of the brightest channel: a few hot pixels (the
    // sun, a lamp) don't make the rest of the picture dark.
    let mut peaks: Vec<f32> = rgba
        .pixels()
        .map(|pixel| pixel.0[..3].iter().copied().fold(0.0_f32, f32::max))
        .filter(|value| value.is_finite())
        .collect();
    peaks.sort_by(f32::total_cmp);
    let white = peaks
        .get((peaks.len() * 995 / 1000).min(peaks.len().saturating_sub(1)))
        .copied()
        .unwrap_or(1.0)
        .max(1.0);
    let encode = |value: f32| {
        let linear = if value.is_finite() {
            value.max(0.0)
        } else {
            0.0
        };
        // Extended Reinhard: 0 stays 0, `white` maps to 1, and values below 1 move little.
        let mapped = linear * (1.0 + linear / (white * white)) / (1.0 + linear);
        let mapped = if white <= 1.0 {
            linear.min(1.0)
        } else {
            mapped.min(1.0)
        };
        let srgb = if mapped <= 0.003_130_8 {
            mapped * 12.92
        } else {
            1.055 * mapped.powf(1.0 / 2.4) - 0.055
        };
        (srgb.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
    };
    if alpha {
        let mut out = RgbaImage::new(width, height);
        for (to, from) in out.pixels_mut().zip(rgba.pixels()) {
            let [r, g, b, a] = from.0;
            to.0 = [
                encode(r),
                encode(g),
                encode(b),
                (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
            ];
        }
        DynamicImage::ImageRgba8(out)
    } else {
        let mut out = RgbImage::new(width, height);
        for (to, from) in out.pixels_mut().zip(rgba.pixels()) {
            let [r, g, b, _] = from.0;
            to.0 = [encode(r), encode(g), encode(b)];
        }
        DynamicImage::ImageRgb8(out)
    }
}
