// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! The frame a video's tile shows when the webview can't play the file (FR-4, M2-9): one picture
//! from FFmpeg, a separate process (BL-5). This module only builds its arguments and says which
//! files are videos; the sidecar runs the program through the host and turns the PNG it prints
//! into a thumbnail with [`crate::thumbs::from_picture`].

use std::path::Path;

use crate::walk::{ByExtension, MediaKind, by_extension};

/// Whether the file name says it is a video (no file is opened).
#[must_use]
pub fn is_video(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        by_extension(&name.to_string_lossy()) == ByExtension::Media(MediaKind::Video)
    })
}

/// Where in the file the picture is taken, in seconds: past a fade-in or a studio logo's first
/// frame, and early enough that a very short clip still has it. A file shorter than this has no
/// frame there, which prints nothing; the sidecar then asks for the first frame ([`FIRST`]).
pub const FRAME_AT: f64 = 1.0;

/// The start of the file: the fallback when [`FRAME_AT`] is past the end.
pub const FIRST: f64 = 0.0;

/// Arguments that print one frame of the first video stream, taken at `at` seconds and scaled
/// down to fit `edge` pixels on its longer side (never up), as a PNG on stdout.
///
/// `-ss` comes before `-i`, so FFmpeg seeks in the container and the cost doesn't grow with the
/// position. The picture is scaled in FFmpeg because a 4K frame is a 20 MB PNG and the host
/// passes a program's output through its message pipe. `-map 0:v:0` skips cover art that comes
/// after the picture, and `-an -sn` keep the other streams out of the way.
#[must_use]
pub fn frame_args(path: &Path, at: f64, edge: u32) -> Vec<String> {
    let seek = format!("{:.3}", at.max(0.0));
    let scale =
        format!("scale=w='min({edge},iw)':h='min({edge},ih)':force_original_aspect_ratio=decrease");
    [
        "-v",
        "error",
        "-nostdin",
        "-ss",
        &seek,
        "-i",
        &path.to_string_lossy(),
        "-an",
        "-sn",
        "-map",
        "0:v:0",
        "-frames:v",
        "1",
        "-vf",
        &scale,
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
