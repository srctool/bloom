// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! FR-18: audio files are found, and each has a picture: its cover art, or a waveform.

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use bloom_core::audio::{self, is_audio};
use bloom_core::thumbs;
use bloom_core::walk::{ByExtension, MediaKind, by_extension, sniff};

#[test]
fn fr18_audio_formats_are_detected_by_extension() {
    // MP3, AAC, FLAC, ALAC (in m4a), Opus, Vorbis (in ogg/oga), WAV, AIFF, WMA and the rest.
    for name in [
        "a.mp3",
        "a.m4a",
        "a.m4b",
        "a.aac",
        "a.flac",
        "a.ogg",
        "a.oga",
        "a.opus",
        "a.wav",
        "a.wave",
        "a.aif",
        "a.aiff",
        "a.aifc",
        "a.wma",
        "a.ape",
        "a.wv",
        "a.mka",
        "a.ac3",
        "a.eac3",
        "a.dts",
        "a.amr",
        "a.caf",
        "a.au",
        "SONG.FLAC",
        "Track 01.Opus",
        "a.b.mp3",
    ] {
        assert_eq!(
            by_extension(name),
            ByExtension::Media(MediaKind::Audio),
            "{name}"
        );
        assert!(is_audio(Path::new(&format!("/music/{name}"))), "{name}");
    }
}

#[test]
fn fr18_other_files_are_not_audio() {
    for name in [
        "a.png",
        "a.mp4",
        "a.mkv",
        "notes.txt",
        "mp3",
        ".mp3",
        "a.mp3.part",
    ] {
        assert!(!is_audio(Path::new(name)), "{name}");
    }
}

#[test]
fn fr18_audio_without_a_telling_extension_is_found_by_its_header() {
    let mut aiff = b"FORM\0\0\0\0AIFF".to_vec();
    aiff.resize(32, 0);
    let mut wav = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    wav.resize(32, 0);
    let mut m4a = b"\0\0\0\x20ftypM4A \0\0\0\0".to_vec();
    m4a.resize(32, 0);
    for (what, header) in [
        ("FLAC", b"fLaC\0\0\0\x22".to_vec()),
        ("MP3 with ID3", b"ID3\x04\0\0\0\0\0\0".to_vec()),
        ("MP3 frames", b"\xff\xfb\x90\0".to_vec()),
        ("AAC ADTS", b"\xff\xf1\x50\x80".to_vec()),
        ("Ogg (Opus, Vorbis)", {
            let mut ogg = b"OggS".to_vec();
            ogg.resize(64, 0);
            ogg
        }),
        ("WAV", wav),
        ("AIFF", aiff),
        ("M4A (AAC, ALAC)", m4a),
        ("WavPack", b"wvpk\0\0\0\0".to_vec()),
        ("Monkey's Audio", b"MAC \x96\x0f".to_vec()),
    ] {
        assert_eq!(sniff(&header), Some(MediaKind::Audio), "{what}");
    }
}

#[test]
fn fr18_the_cover_and_peak_commands_read_only_the_wanted_streams() {
    let path = Path::new("/music/a b.flac");
    let cover = audio::cover_args(path);
    assert_eq!(
        cover.join(" "),
        "-v error -i /music/a b.flac -an -map 0:v:0 -frames:v 1 -c:v png -f image2pipe pipe:1"
    );
    let peaks = audio::peaks_args(path);
    assert_eq!(
        peaks.join(" "),
        "-v error -i /music/a b.flac -vn -map 0:a:0 -ac 1 -ar 1000 -c:a pcm_s16le -f s16le pipe:1"
    );
}

fn samples(values: &[i16]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

#[test]
fn fr18_peaks_are_the_loudest_sample_of_each_share_scaled_to_the_loudest() {
    let bytes = samples(&[100, -200, 50, 0, -400, 300, 0, 0]);
    assert_eq!(audio::peaks(&bytes, 4), vec![0.5, 0.125, 1.0, 0.0]);
    // Fewer samples than buckets: one peak for each sample.
    assert_eq!(audio::peaks(&samples(&[10, -20]), 8), vec![0.5, 1.0]);
    // The most negative sample doesn't overflow.
    assert_eq!(audio::peaks(&samples(&[i16::MIN, 0]), 2), vec![1.0, 0.0]);
    assert_eq!(audio::peaks(&samples(&[0, 0, 0, 0]), 2), vec![0.0, 0.0]);
    assert!(audio::peaks(&[], 4).is_empty());
    assert!(audio::peaks(&[1], 4).is_empty(), "half a sample is nothing");
    assert!(audio::peaks(&samples(&[1]), 0).is_empty());
}

fn webp_size(bytes: &[u8]) -> (u32, u32) {
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::WebP).unwrap();
    (image.width(), image.height())
}

#[test]
fn fr18_a_waveform_is_a_webp_with_bars_where_the_sound_is() {
    let peaks: Vec<f32> = (0..64).map(|i| if i < 32 { 0.0 } else { 1.0 }).collect();
    let webp = thumbs::waveform(&peaks, 128).unwrap();
    assert_eq!(webp_size(&webp), (128, 96));
    let picture = image::load_from_memory_with_format(&webp, image::ImageFormat::WebP)
        .unwrap()
        .to_rgb8();
    let lum = |x, y| u32::from(picture.get_pixel(x, y)[0]);
    // The quiet half is dark all the way up; the loud half is light well away from the middle.
    assert!(lum(20, 10) < 80);
    assert!(lum(100, 10) > 100, "{}", lum(100, 10));
    assert!(thumbs::waveform(&[], 128).is_err());
}

#[test]
fn fr18_cover_art_is_scaled_to_a_thumbnail() {
    let mut png = Vec::new();
    image::RgbImage::from_pixel(600, 400, image::Rgb([200, 30, 30]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let webp = thumbs::from_picture(&png, 256).unwrap();
    assert_eq!(webp_size(&webp), (256, 171));
    assert!(thumbs::from_picture(b"not a picture", 256).is_err());
}

/// Whether `program` runs; the real-FFmpeg tests say so and stop when it doesn't (AGENTS.md §4).
fn available(program: &str) -> bool {
    Command::new(program)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn ffmpeg(dir: &Path, args: &[&str]) -> bool {
    Command::new("ffmpeg")
        .current_dir(dir)
        .args(["-v", "error", "-y"])
        .args(args)
        .status()
        .is_ok_and(|status| status.success())
}

fn run(args: &[String]) -> Option<Vec<u8>> {
    let out = Command::new("ffmpeg").args(args).output().unwrap();
    out.status.success().then_some(out.stdout)
}

/// A one-second tone with `cover.png` as its cover art in `name`'s container.
fn with_cover(dir: &Path, name: &str, extra: &[&str]) -> PathBuf {
    let mut args = vec![
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=1",
        "-i",
        "cover.png",
        "-map",
        "0:a",
        "-map",
        "1:v",
        "-c:v",
        "mjpeg",
        "-disposition:v",
        "attached_pic",
    ];
    args.extend_from_slice(extra);
    args.push(name);
    assert!(ffmpeg(dir, &args), "ffmpeg made {name}");
    dir.join(name)
}

#[test]
fn fr18_real_cover_art_is_extracted_from_files_with_tags() {
    if !available("ffmpeg") {
        eprintln!("skipped: ffmpeg isn't on PATH (it always runs in CI)");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    image::RgbImage::from_pixel(300, 300, image::Rgb([20, 160, 40]))
        .save(dir.path().join("cover.png"))
        .unwrap();
    let files = [
        with_cover(dir.path(), "a.mp3", &["-id3v2_version", "3"]),
        with_cover(dir.path(), "a.flac", &["-c:a", "flac"]),
        with_cover(dir.path(), "a.m4a", &["-c:a", "aac"]),
    ];
    for path in &files {
        let picture = run(&audio::cover_args(path)).unwrap_or_else(|| panic!("{path:?}: no cover"));
        let webp = thumbs::from_picture(&picture, 128).unwrap();
        assert_eq!(webp_size(&webp), (128, 128), "{path:?}");
        let pixel = image::load_from_memory(&webp).unwrap().to_rgb8();
        let [r, g, _] = pixel.get_pixel(64, 64).0;
        assert!(g > r + 60, "{path:?}: the cover's green is kept ({r}, {g})");
    }
}

#[test]
fn fr18_real_file_without_a_cover_has_none_and_a_waveform_instead() {
    if !available("ffmpeg") {
        eprintln!("skipped: ffmpeg isn't on PATH (it always runs in CI)");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    assert!(ffmpeg(
        dir.path(),
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-c:a",
            "libopus",
            "a.opus"
        ],
    ));
    let path = dir.path().join("a.opus");
    assert!(
        run(&audio::cover_args(&path)).is_none(),
        "no cover in a bare file"
    );
    let pcm = run(&audio::peaks_args(&path)).unwrap();
    // Two seconds at 1 kHz, give or take the codec's padding.
    assert!((3_800..4_400).contains(&pcm.len()), "{}", pcm.len());
    let peaks = audio::peaks(&pcm, 100);
    assert_eq!(peaks.len(), 100);
    assert!(peaks.iter().filter(|peak| **peak > 0.5).count() > 80);
    assert_eq!(
        webp_size(&thumbs::waveform(&peaks, 200).unwrap()),
        (200, 150)
    );
}
