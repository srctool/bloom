// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! FR-20: pictures the webview can't show get thumbnails and previews, one decoder per format.
//! Every file is generated here (or is the tiny synthetic `tiny.heic`), never someone's photo.

#![allow(clippy::unwrap_used)]

use std::io::Cursor;
use std::path::{Path, PathBuf};

use bloom_core::decode::{self, Format};
use bloom_core::thumbs::{self, DECODE_BUDGET, ThumbError};
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};

/// The decoded WebP of `path` at a long edge of `edge`.
fn picture(path: &Path, edge: u32) -> RgbImage {
    let webp = thumbs::scaled(path, edge).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    image::load_from_memory_with_format(&webp, ImageFormat::WebP)
        .unwrap()
        .to_rgb8()
}

fn near(pixel: &Rgb<u8>, want: [u8; 3]) -> bool {
    pixel
        .0
        .iter()
        .zip(want)
        .all(|(have, want)| have.abs_diff(want) < 40)
}

const RED: [u8; 3] = [220, 30, 30];
const BLUE: [u8; 3] = [30, 40, 220];

/// Left half red, right half blue.
fn halves(width: u32, height: u32) -> RgbImage {
    RgbImage::from_fn(width, height, |x, _| {
        Rgb(if x < width / 2 { RED } else { BLUE })
    })
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn encoded(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, format).unwrap();
    bytes.into_inner()
}

// ---- which files need a decoder -------------------------------------------------------------

#[test]
fn fr20_each_format_is_named_by_its_extension() {
    for (name, want) in [
        ("a.heic", Some(Format::Heic)),
        ("a.HEIF", Some(Format::Heic)),
        ("a.cr2", Some(Format::Raw)),
        ("a.cr3", Some(Format::Raw)),
        ("a.nef", Some(Format::Raw)),
        ("a.arw", Some(Format::Raw)),
        ("a.dng", Some(Format::Raw)),
        ("a.raf", Some(Format::Raw)),
        ("a.orf", Some(Format::Raw)),
        ("a.tif", Some(Format::Tiff)),
        ("a.TIFF", Some(Format::Tiff)),
        ("a.psd", Some(Format::Psd)),
        ("a.jxl", Some(Format::Jxl)),
        ("a.exr", Some(Format::Exr)),
        ("a.hdr", Some(Format::Hdr)),
        ("a.png", None),
        ("a.tga", None),
        ("a.mp4", None),
    ] {
        assert_eq!(decode::format(Path::new(name)), want, "{name}");
    }
}

#[test]
fn fr20_what_a_webview_shows_by_itself_is_not_decoded() {
    for name in [
        "a.jpg", "a.PNG", "a.gif", "a.webp", "a.bmp", "a.svg", "a.ico",
    ] {
        assert!(decode::webview_shows(Path::new(name)), "{name}");
    }
    for name in [
        "a.heic", "a.tif", "a.psd", "a.jxl", "a.exr", "a.hdr", "a.tga", "a.cr3", "a.dng",
    ] {
        assert!(!decode::webview_shows(Path::new(name)), "{name}");
    }
}

// ---- BMP, ICO, TGA (image's own) ------------------------------------------------------------

#[test]
fn fr20_bmp_ico_and_tga_have_thumbnails() {
    let dir = tempfile::tempdir().unwrap();
    let source = DynamicImage::ImageRgb8(halves(120, 80));
    let bmp = write(dir.path(), "a.bmp", &encoded(&source, ImageFormat::Bmp));
    let tga = write(dir.path(), "a.tga", &encoded(&source, ImageFormat::Tga));
    // ICO's PNG entries are RGBA.
    let small = DynamicImage::ImageRgba8(DynamicImage::ImageRgb8(halves(64, 64)).to_rgba8());
    let ico = write(dir.path(), "a.ico", &encoded(&small, ImageFormat::Ico));
    for (path, edge) in [(&bmp, 60), (&tga, 60), (&ico, 32)] {
        let image = picture(path, edge);
        assert!(image.width().max(image.height()) <= edge, "{path:?}");
        let (w, h) = image.dimensions();
        assert!(near(image.get_pixel(w / 5, h / 2), RED), "{path:?}");
        assert!(near(image.get_pixel(w * 4 / 5, h / 2), BLUE), "{path:?}");
    }
}

// ---- TIFF, with pages -----------------------------------------------------------------------

fn tiff_pages(path: &Path, pages: &[(u32, u32, [u8; 3])]) {
    use tiff::encoder::{TiffEncoder, colortype};
    let mut encoder = TiffEncoder::new(std::fs::File::create(path).unwrap()).unwrap();
    for &(width, height, color) in pages {
        let data: Vec<u8> = (0..width * height).flat_map(|_| color).collect();
        encoder
            .write_image::<colortype::RGB8>(width, height, &data)
            .unwrap();
    }
}

#[test]
fn fr20_a_multi_page_tiff_counts_its_pages_and_shows_each() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scan.tiff");
    tiff_pages(
        &path,
        &[(80, 60, RED), (40, 90, BLUE), (30, 30, [20, 200, 20])],
    );
    assert_eq!(decode::pages(&path), 3);
    for (page, want, shape) in [
        (0, RED, (80, 60)),
        (1, BLUE, (40, 90)),
        (2, [20, 200, 20], (30, 30)),
    ] {
        let webp = thumbs::scaled_page(&path, 256, page).unwrap();
        let image = image::load_from_memory(&webp).unwrap().to_rgb8();
        assert_eq!(image.dimensions(), shape, "page {page}");
        assert!(
            near(image.get_pixel(shape.0 / 2, shape.1 / 2), want),
            "page {page}"
        );
    }
    // A page that isn't there is an error, not page 0 again.
    assert!(thumbs::scaled_page(&path, 256, 3).is_err());
}

#[test]
fn fr20_a_single_page_tiff_and_other_files_have_one_page() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("one.tif");
    tiff_pages(&path, &[(10, 10, RED)]);
    assert_eq!(decode::pages(&path), 1);
    let png = write(
        dir.path(),
        "a.png",
        &encoded(&DynamicImage::ImageRgb8(halves(4, 4)), ImageFormat::Png),
    );
    assert_eq!(decode::pages(&png), 1);
    assert_eq!(decode::pages(&dir.path().join("missing.tif")), 1);
}

#[test]
fn fr20_a_tiff_thumbnail_is_the_first_page() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scan.tif");
    tiff_pages(&path, &[(100, 50, RED), (50, 100, BLUE)]);
    let image = picture(&path, 64);
    assert_eq!(image.dimensions(), (64, 32));
    assert!(near(image.get_pixel(32, 16), RED));
}

// ---- PSD ------------------------------------------------------------------------------------

/// A Photoshop file with only its flattened composite: RGB, 8 bits, uncompressed.
fn psd_bytes(width: u32, height: u32, color_at: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
    let mut bytes = b"8BPS".to_vec();
    bytes.extend(1_u16.to_be_bytes()); // version
    bytes.extend([0; 6]);
    bytes.extend(3_u16.to_be_bytes()); // channels
    bytes.extend(height.to_be_bytes());
    bytes.extend(width.to_be_bytes());
    bytes.extend(8_u16.to_be_bytes()); // depth
    bytes.extend(3_u16.to_be_bytes()); // RGB
    bytes.extend(0_u32.to_be_bytes()); // colour mode data
    bytes.extend(0_u32.to_be_bytes()); // image resources
    bytes.extend(0_u32.to_be_bytes()); // layer and mask information
    bytes.extend(0_u16.to_be_bytes()); // raw image data
    for channel in 0..3 {
        for y in 0..height {
            for x in 0..width {
                bytes.push(color_at(x, y)[channel]);
            }
        }
    }
    bytes
}

#[test]
fn fr20_a_psd_shows_its_flattened_composite() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        "art.psd",
        &psd_bytes(120, 80, |x, _| if x < 60 { RED } else { BLUE }),
    );
    assert_eq!(decode::size(&path, Format::Psd, 0).unwrap(), (120, 80));
    let image = picture(&path, 60);
    assert_eq!(image.dimensions(), (60, 40));
    assert!(near(image.get_pixel(10, 20), RED));
    assert!(near(image.get_pixel(50, 20), BLUE));
}

#[test]
fn fr20_a_file_that_is_not_a_psd_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "bad.psd", b"not photoshop at all, not at all");
    assert!(matches!(
        thumbs::scaled(&path, 64),
        Err(ThumbError::Decode { .. })
    ));
}

// ---- JPEG XL --------------------------------------------------------------------------------

fn jxl_bytes(image: &RgbImage) -> Vec<u8> {
    use zune_heic::zune_core::bit_depth::BitDepth;
    use zune_heic::zune_core::colorspace::ColorSpace;
    use zune_heic::zune_core::options::EncoderOptions;
    let options = EncoderOptions::new(
        image.width() as usize,
        image.height() as usize,
        ColorSpace::RGB,
        BitDepth::Eight,
    );
    let mut out = Vec::new();
    zune_jpegxl::JxlSimpleEncoder::new(image.as_raw(), options)
        .encode(&mut out)
        .unwrap();
    out
}

#[test]
fn fr20_a_jpeg_xl_file_is_decoded() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "a.jxl", &jxl_bytes(&halves(96, 64)));
    assert_eq!(decode::size(&path, Format::Jxl, 0).unwrap(), (96, 64));
    let image = picture(&path, 48);
    assert_eq!(image.dimensions(), (48, 32));
    assert!(
        near(image.get_pixel(8, 16), RED),
        "{:?}",
        image.get_pixel(8, 16)
    );
    assert!(
        near(image.get_pixel(40, 16), BLUE),
        "{:?}",
        image.get_pixel(40, 16)
    );
}

// ---- HEIC -----------------------------------------------------------------------------------

#[test]
fn fr20_a_heic_file_is_decoded() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/images/tiny.heic");
    assert_eq!(decode::size(&path, Format::Heic, 0).unwrap(), (96, 64));
    let image = picture(&path, 48);
    assert_eq!(image.dimensions(), (48, 32));
    // Left red, right blue, as HEVC's lossy colours allow.
    assert!(image.get_pixel(8, 16)[0] > 150 && image.get_pixel(8, 16)[2] < 100);
    assert!(image.get_pixel(40, 16)[2] > 150 && image.get_pixel(40, 16)[0] < 100);
}

#[test]
fn fr20_a_damaged_heic_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/images/tiny.heic"),
    )
    .unwrap();
    let cut = write(dir.path(), "cut.heic", &bytes[..bytes.len() / 2]);
    assert!(thumbs::scaled(&cut, 64).is_err());
    let junk = write(dir.path(), "junk.heic", &[7; 300]);
    assert!(thumbs::scaled(&junk, 64).is_err());
}

// ---- RAW (the embedded preview) -------------------------------------------------------------

fn jpeg(width: u32, height: u32) -> Vec<u8> {
    encoded(
        &DynamicImage::ImageRgb8(halves(width, height)),
        ImageFormat::Jpeg,
    )
}

/// A TIFF-based RAW (like NEF or ARW): a first directory holding only the orientation, a tiny
/// thumbnail JPEG, some sensor-looking bytes, then the camera's full-size preview JPEG.
fn tiff_raw(orientation: u16) -> Vec<u8> {
    let mut bytes = b"II*\0".to_vec();
    bytes.extend(8_u32.to_le_bytes());
    bytes.extend(1_u16.to_le_bytes());
    for field in [0x0112_u16, 3] {
        bytes.extend(field.to_le_bytes());
    }
    bytes.extend(1_u32.to_le_bytes());
    bytes.extend(orientation.to_le_bytes());
    bytes.extend([0, 0]);
    bytes.extend(0_u32.to_le_bytes());
    bytes.extend(jpeg(32, 24));
    bytes.extend((0..5000_u32).map(|i| (i * 7 % 251) as u8));
    bytes.extend(jpeg(240, 160));
    bytes.extend([0; 100]);
    bytes
}

#[test]
fn fr20_a_tiff_based_raw_shows_its_largest_embedded_preview() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.nef", "a.arw", "a.cr2", "a.dng", "a.orf"] {
        let path = write(dir.path(), name, &tiff_raw(1));
        let preview = decode::raw_preview(&path).unwrap();
        assert_eq!((preview.width, preview.height), (240, 160), "{name}");
        let image = picture(&path, 120);
        assert_eq!(image.dimensions(), (120, 80), "{name}");
        assert!(near(image.get_pixel(20, 40), RED), "{name}");
        assert!(near(image.get_pixel(100, 40), BLUE), "{name}");
    }
}

#[test]
fn fr20_a_raw_files_own_orientation_turns_the_preview() {
    let dir = tempfile::tempdir().unwrap();
    // 6: the camera was turned, so the picture is rotated a quarter turn clockwise.
    let path = write(dir.path(), "a.nef", &tiff_raw(6));
    let image = picture(&path, 120);
    assert_eq!(image.dimensions(), (80, 120));
    // The left (red) half is now on top.
    assert!(near(image.get_pixel(40, 20), RED));
    assert!(near(image.get_pixel(40, 100), BLUE));
}

#[test]
fn fr20_a_raw_in_a_box_container_has_its_preview_found_too() {
    // CR3 is ISO base media: a JPEG sits inside one of its boxes.
    let mut bytes = b"\0\0\0\x18ftypcrx \0\0\0\x01crx isom".to_vec();
    bytes.extend([0; 40]);
    bytes.extend(jpeg(200, 150));
    bytes.extend([0; 40]);
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "a.cr3", &bytes);
    let image = picture(&path, 100);
    assert_eq!(image.dimensions(), (100, 75));
}

#[test]
fn fr20_a_raw_without_a_jpeg_has_no_picture_and_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "a.nef", &tiff_raw(1)[..30]);
    let error = thumbs::scaled(&path, 64).unwrap_err();
    assert!(error.to_string().contains("no JPEG preview"), "{error}");
}

#[test]
fn fr20_a_preview_that_starts_across_a_read_boundary_is_found() {
    // The scan reads in blocks; a JPEG whose first bytes straddle one must still be seen.
    let dir = tempfile::tempdir().unwrap();
    for pad in [
        1024 * 1024 - 3,
        1024 * 1024 - 2,
        1024 * 1024 - 1,
        1024 * 1024,
    ] {
        let mut bytes = vec![0_u8; pad];
        bytes.extend(jpeg(80, 60));
        let path = write(dir.path(), "a.nef", &bytes);
        let preview = decode::raw_preview(&path).unwrap();
        assert_eq!(
            (preview.offset, preview.width),
            (pad as u64, 80),
            "pad {pad}"
        );
    }
}

// ---- EXR and HDR ----------------------------------------------------------------------------

/// A floating-point picture: a ramp from black to `peak` across, with a dim left edge.
fn ramp(width: u32, height: u32, peak: f32) -> image::Rgb32FImage {
    image::Rgb32FImage::from_fn(width, height, |x, _| {
        let v = peak * x as f32 / (width - 1) as f32;
        image::Rgb([v, v, v])
    })
}

#[test]
fn fr20_an_exr_is_tone_mapped_not_clipped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.exr");
    DynamicImage::ImageRgb32F(ramp(64, 8, 16.0))
        .save(&path)
        .unwrap();
    let image = picture(&path, 64);
    let at = |x: u32| u32::from(image.get_pixel(x, 4)[0]);
    // Dark stays dark, brighter is brighter all the way, and 16 times white isn't all white.
    assert!(at(0) < 10);
    assert!(at(16) < at(32) && at(32) < at(48) && at(48) <= at(63));
    assert!(
        at(32) < 250,
        "the middle of the ramp ({}) isn't clipped",
        at(32)
    );
    assert!(at(63) > 200);
}

#[test]
fn fr20_an_exr_within_range_is_only_gamma_encoded() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.exr");
    DynamicImage::ImageRgb32F(image::Rgb32FImage::from_pixel(
        8,
        8,
        image::Rgb([0.5, 0.5, 0.5]),
    ))
    .save(&path)
    .unwrap();
    let image = picture(&path, 8);
    // Linear 0.5 is 188 in sRGB.
    assert!(
        image.get_pixel(4, 4)[0].abs_diff(188) <= 3,
        "{}",
        image.get_pixel(4, 4)[0]
    );
}

#[test]
fn fr20_a_radiance_hdr_is_decoded_and_tone_mapped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.hdr");
    let ramp = ramp(64, 8, 8.0);
    let pixels: Vec<Rgb<f32>> = ramp.pixels().copied().collect();
    let file = std::fs::File::create(&path).unwrap();
    image::codecs::hdr::HdrEncoder::new(file)
        .encode(&pixels, 64, 8)
        .unwrap();
    let image = picture(&path, 64);
    assert!(image.get_pixel(0, 4)[0] < 10);
    assert!(image.get_pixel(63, 4)[0] > 200);
    assert!(image.get_pixel(32, 4)[0] < 250);
}

// ---- memory (NFR-1, NFR-5) ------------------------------------------------------------------

#[test]
fn nfr5_concurrent_decodes_of_big_pictures_stay_inside_the_budget() {
    let dir = tempfile::tempdir().unwrap();
    // Each is about 24 MB to decode by the format's own estimate, so three never run together.
    let psd = write(
        dir.path(),
        "big.psd",
        &psd_bytes(1200, 1000, |x, y| [(x % 251) as u8, (y % 251) as u8, 90]),
    );
    let tiff = dir.path().join("big.tif");
    tiff_pages(&tiff, &[(100, 100, RED), (1200, 1000, BLUE)]);
    std::thread::scope(|scope| {
        for round in 0..6 {
            let (psd, tiff) = (psd.clone(), tiff.clone());
            scope.spawn(move || {
                if round % 2 == 0 {
                    thumbs::scaled(&psd, 128).unwrap();
                } else {
                    thumbs::scaled_page(&tiff, 128, 1).unwrap();
                }
            });
        }
    });
    let peak = thumbs::decode_peak();
    assert!(peak > 0, "the decodes were counted");
    assert!(peak <= DECODE_BUDGET, "{peak} > {DECODE_BUDGET}");
}

#[test]
fn nfr5_a_picture_too_large_to_decode_is_refused_before_it_is_read() {
    let dir = tempfile::tempdir().unwrap();
    // A PSD header that claims 60 000 x 60 000 pixels, with nothing behind it.
    let mut header = psd_bytes(1, 1, |_, _| [0; 3]);
    header[14..18].copy_from_slice(&60_000_u32.to_be_bytes());
    header[18..22].copy_from_slice(&60_000_u32.to_be_bytes());
    let path = write(dir.path(), "huge.psd", &header);
    let error = thumbs::scaled(&path, 128).unwrap_err();
    assert!(error.to_string().contains("too large"), "{error}");
}
