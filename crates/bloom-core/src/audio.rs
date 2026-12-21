// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! What an audio file shows in place of a picture (FR-18, UI B7): its cover art when it has any,
//! otherwise a waveform. FFmpeg does the decoding in a separate process (BL-5); this module only
//! builds its arguments and turns what it prints into a peak list.
//!
//! Cover art lives in the file's tags (ID3 `APIC`, FLAC `PICTURE`, MP4 `covr`, Ogg
//! `METADATA_BLOCK_PICTURE`), which FFmpeg presents as an `attached_pic` video stream whatever the
//! container, so one command covers them all.

use std::path::Path;

use crate::walk::{ByExtension, MediaKind, by_extension};

/// Whether the file name says it is audio (the thumbnail maker's choice; no file is opened).
#[must_use]
pub fn is_audio(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        by_extension(&name.to_string_lossy()) == ByExtension::Media(MediaKind::Audio)
    })
}

/// Sample rate the peaks are read at. A peak list needs the envelope, not the sound: 1 kHz mono
/// is 2 kB a second, so the sidecar's 8 MiB keep covers more than an hour.
pub const PEAK_RATE: u32 = 1000;

/// Arguments that print the file's cover art, as a PNG, on stdout; they fail when it has none.
#[must_use]
pub fn cover_args(path: &Path) -> Vec<String> {
    [
        "-v",
        "error",
        "-i",
        &path.to_string_lossy(),
        "-an",
        "-map",
        "0:v:0",
        "-frames:v",
        "1",
        "-c:v",
        "png",
        "-f",
        "image2pipe",
        "pipe:1",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

/// Arguments that print the first audio stream as mono signed 16-bit little-endian samples at
/// [`PEAK_RATE`] on stdout, for [`peaks`].
#[must_use]
pub fn peaks_args(path: &Path) -> Vec<String> {
    let rate = PEAK_RATE.to_string();
    [
        "-v",
        "error",
        "-i",
        &path.to_string_lossy(),
        "-vn",
        "-map",
        "0:a:0",
        "-ac",
        "1",
        "-ar",
        &rate,
        "-c:a",
        "pcm_s16le",
        "-f",
        "s16le",
        "pipe:1",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

/// `buckets` peaks, each the loudest sample of its share of `samples` (signed 16-bit little-endian),
/// scaled so the loudest of all is 1.0. Silence gives zeros; no samples give none.
#[must_use]
pub fn peaks(samples: &[u8], buckets: usize) -> Vec<f32> {
    let count = samples.len() / 2;
    if count == 0 || buckets == 0 {
        return Vec::new();
    }
    let sample =
        |at: usize| i32::from(i16::from_le_bytes([samples[at * 2], samples[at * 2 + 1]])).abs();
    let buckets = buckets.min(count);
    let loudest: Vec<i32> = (0..buckets)
        .map(|bucket| {
            let (from, to) = (bucket * count / buckets, (bucket + 1) * count / buckets);
            (from..to).map(sample).max().unwrap_or(0)
        })
        .collect();
    let top = loudest.iter().copied().max().unwrap_or(0);
    if top == 0 {
        return vec![0.0; buckets];
    }
    loudest
        .iter()
        .map(|peak| *peak as f32 / top as f32)
        .collect()
}
