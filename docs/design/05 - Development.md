---
tags: [bloom, development]
status: seedling
---
<!-- Generated from the Bloom design notes by scripts/sync-design-docs.py. Edit the notes, not this file. -->

# 05 - Development

Shared: Repository Template, Conventions, Testing, CI and Release.

## Repository

```
bloom/
├── sprout.toml
├── crates/
│   ├── bloom-core/          walk, sort, index, thumbs, decode, play, ffmpeg, cache
│   └── bloom-sidecar/
├── views/
│   ├── shared/
│   ├── folders/
│   ├── gallery/
│   └── viewer/
├── protocol/schema/
└── tests/
    ├── fixtures/media/      small CC0 images, videos and audio in every supported format, plus corrupt ones
    ├── fixtures/formats/    script: makes short clips in every container and codec pair with FFmpeg (not committed)
    ├── fixtures/gen/        script: 10,000 images in nested folders with a fixed seed
    └── e2e/
```

## Manifest essentials

```toml
id = "srctool.bloom"
name = "Bloom"
license = "MPL-2.0"

[[parts]]
id = "gallery"
required = true
memory = { views = "100MB", sidecar = "60MB" }

[[parts]]
id = "viewer"
required = true

[[parts]]
id = "video"

[[parts]]
id = "formats"            # any format through FFmpeg (BL-5)
memory = { sidecar = "40MB" }
permissions = { process = ["ffmpeg", "ffprobe"], network = ["github.com", "objects.githubusercontent.com"] }

[[contributes.openers]]
files = ["image/*", "video/*", "audio/*", "*.heic", "*.cr2", "*.cr3", "*.nef", "*.arw", "*.dng", "*.psd", "*.jxl", "*.exr", "*.mkv", "*.avi", "*.flac", "*.opus"]

[[contributes.systemActions]]
id = "openInBloom"
title = "Open in Bloom"
command = "bloom.open"
matches = ["folder", "image/*", "video/*", "audio/*"]
runs = "window"

[permissions]
fs = ["project:read"]
```

## Risky areas and what must be tested

| Area | Must cover |
|---|---|
| Natural sort | numbers with leading zeros, mixed case, Unicode (NFC and NFD), dots in names |
| Walking | symlink loops, unreadable folders, 100k files, `.gitignore` on and off |
| Thumbnails | every format, EXIF rotation, huge images (100 MP) without running out of memory, corrupt files |
| Cache | invalidation on change; size bound; concurrent requests for the same item |
| Watching | add, remove, rename, move between folders while the grid is open |
| Video | seek with range requests; formats per OS |
| Play plans | the plan table per OS capability set (direct, remux, transcode) as table-driven tests; FFmpeg arguments golden-tested |
| Remux and transcode | start, seek, track switch and stop on every fixture clip; no FFmpeg left running after stop, item change or freeze; HDR tone mapping; slow-machine fallback to 1080p and 720p |
| FFmpeg sources | system, setting, downloaded; a checksum mismatch refuses the download; a too-old FFmpeg is reported |
| Images beyond the webview | HEIC, RAW (preview and full), multi-page TIFF, PSD, JXL, EXR on all three OSes |

## Everyday commands

| Command | Does |
|---|---|
| `pnpm dev` | on the fake host with `tests/fixtures/media` |
| `pnpm gen:large` | builds the 10,000-image folder for performance checks |
| `cargo bench -p bloom-core` | sort and thumbnail benchmarks |
| `pnpm gen:formats` | makes the container and codec clips with the local FFmpeg |
