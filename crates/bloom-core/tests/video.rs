// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! FR-4: the FFmpeg arguments for a video's frame, and which files are videos.

use std::path::Path;

use bloom_core::video::{FIRST, FRAME_AT, frame_args, is_video};

#[test]
fn fr4_the_frame_arguments_are_golden() {
    assert_eq!(
        frame_args(Path::new("/m/clip.mkv"), FRAME_AT, 256),
        [
            "-v",
            "error",
            "-nostdin",
            "-ss",
            "1.000",
            "-i",
            "/m/clip.mkv",
            "-an",
            "-sn",
            "-map",
            "0:v:0",
            "-frames:v",
            "1",
            "-vf",
            "scale=w='min(256,iw)':h='min(256,ih)':force_original_aspect_ratio=decrease",
            "-c:v",
            "png",
            "-f",
            "image2pipe",
            "pipe:1",
        ]
    );
}

#[test]
fn fr4_the_first_frame_is_asked_for_at_zero_and_the_edge_follows_the_tile_size() {
    let args = frame_args(Path::new("a.avi"), FIRST, 512);
    let at = args.iter().position(|arg| arg == "-ss").unwrap();
    assert_eq!(args[at + 1], "0.000");
    assert!(args.iter().any(|arg| arg.contains("min(512,iw)")));
}

#[test]
fn fr4_a_negative_time_is_the_start_and_the_seek_comes_before_the_input() {
    let args = frame_args(Path::new("a.wmv"), -3.0, 256);
    let seek = args.iter().position(|arg| arg == "-ss").unwrap();
    let input = args.iter().position(|arg| arg == "-i").unwrap();
    assert_eq!(args[seek + 1], "0.000");
    assert!(seek < input, "a container seek, not a read up to the time");
    // A path starting with a dash is the value of -i, not an option.
    assert_eq!(args[input + 1], "a.wmv");
}

#[test]
fn fr4_videos_are_told_from_their_names() {
    for name in [
        "a.mkv",
        "a.AVI",
        "a.wmv",
        "a.mp4",
        "a.mov",
        "a.webm",
        "a.m4v",
        "dir/a.flv",
    ] {
        assert!(is_video(Path::new(name)), "{name}");
    }
    for name in ["a.jpg", "a.flac", "a.opus", "a.txt", "mkv"] {
        assert!(!is_video(Path::new(name)), "{name}");
    }
}
