---
tags: [bloom, architecture]
status: seedling
---
<!-- Generated from the Bloom design notes by scripts/sync-design-docs.py. Edit the notes, not this file. -->

# 02 - Architecture

## Shape

```mermaid
flowchart LR
    subgraph VIEWS["views"]
        FOL["folder tree (side when docked, overlay when peeking)"]
        GAL["gallery (main): virtualized grid"]
        VW["viewer (main): carousel, video"]
    end
    HOST["Croft host: fs, fs.changed, streams, openers, system actions"]
    subgraph SIDE["bloom-sidecar (Rust)"]
        WALK["walker + natural sort"]
        IDX["index: sections and items"]
        TH["thumbnailer (pool)"]
        CACHE[("thumbnail cache")]
        PLAY["player: probe, remux, transcode"]
    end
    FF["ffmpeg / ffprobe (separate process)"]
    VIEWS -- "plugin API" --> HOST -- "JSON-RPC + streams" --> SIDE
    TH --> CACHE
    PLAY -- "host process API" --> FF
```

## Components

| Unit | Holds |
|---|---|
| `bloom-core::walk` | walks the root with the `ignore` crate (honours `.gitignore` by setting), media detection by extension and magic bytes |
| `bloom-core::sort` | natural sort key (digits as numbers, case-folded, Unicode NFC) |
| `bloom-core::index` | sections (folder path, items), item ids, incremental updates from `fs.changed` |
| `bloom-core::thumbs` | image decode and resize (`image` crate; HEIC on macOS through the OS); video first frame through the OS (AVFoundation, Media Foundation, GStreamer) |
| `bloom-core::decode` | images the webview can't show: HEIC/HEIF, RAW (embedded preview, then full decode), TIFF, PSD composite, JPEG XL, EXR/HDR; Rust crates first, FFmpeg as the fallback decoder |
| `bloom-core::play` | probe (`ffprobe` JSON), the play plan (direct, remux, transcode) against the view's reported capabilities, FFmpeg argument building, hardware encoder detection |
| `bloom-core::ffmpeg` | find FFmpeg (setting, `PATH`, downloaded copy), version check, the pinned download list with checksums |
| `bloom-core::cache` | content-keyed cache (path + size + mtime → hash), LRU bounded |
| `bloom-sidecar` | RPC, thumbnail requests prioritized by what's visible |
| `views/gallery` | `@lit-labs/virtualizer` grid with section headers |
| `views/viewer` | image canvas with zoom and pan; HTML `<video>` and `<audio>` for direct playback; a Media Source Extensions player for remuxed and transcoded streams; track and subtitle menus |

## Media path

- **Thumbnails:** the view asks for the visible items' thumbnails (and a margin); the sidecar answers from the cache or queues work, highest priority first; results come as small WebP blobs over a stream.
- **Full images and video:** the view loads them through the host's file streaming URL for the sprout (`sprout://srctool.bloom/media/<token>`), which supports range requests so videos seek. No copy is made.
- **Playing any format (BL-5).** The viewer reports what its webview can play (`canPlayType`, `MediaSource.isTypeSupported`). The sidecar probes the file with `ffprobe` and picks a plan:

| Plan | When | How |
|---|---|---|
| **Direct** | the webview plays the container and codecs | the host's file streaming URL (BL-2) |
| **Remux** | codecs supported, container not (MKV, AVI, TS, FLV with H.264/AAC; MOV on Windows) | `ffmpeg -c copy` to fragmented MP4, no re-encoding |
| **Transcode** | a codec isn't supported (HEVC or AV1 where missing, ProRes, MPEG-2, VC-1, WMV, DivX, Theora, …) | H.264/AAC fragmented MP4, hardware encoder when present (VideoToolbox, NVENC, QSV, AMF, VA-API), HDR tone-mapped to SDR, image subtitles burned in |

  Remux and transcode output reaches the viewer as a **stream** from the sidecar (the host's `streams` API) and plays through Media Source Extensions. A seek stops FFmpeg and starts it again at the new time (`-ss` before `-i`). Audio files follow the same plans (Opus, FLAC and MP3 play directly in most webviews; WMA, APE and others are transcoded to AAC).
- **FFmpeg is a separate program**, run through the host's `process` API, never linked into the sidecar. It comes from the system or from **Get FFmpeg**, a pinned LGPL build downloaded on request (FR-17).

## Storage

| What | Where |
|---|---|
| Thumbnail cache | the sprout's cache folder, bounded |
| Collapsed sections, thumbnail size, last position | project state |
| Settings (cache size, include hidden, follow `.gitignore`) | the host's settings |

## Permissions

| Permission | For |
|---|---|
| `fs` project read | walking and reading media |
| `fs` project write (Rename, Move to Trash only) | through the host's file API |
| `process`: `ffmpeg`, `ffprobe` (part `formats`) | probing, remuxing, transcoding, decoding images the crates can't |
| `network`: `github.com`, `objects.githubusercontent.com` (part `formats`) | Get FFmpeg only, when the user asks |
| `fs` own storage | the downloaded FFmpeg and the thumbnail cache |

## Errors

| Code | When |
|---|---|
| `bloom-thumb-decode-failed` | a corrupt or unsupported image; the tile shows a placeholder |
| `bloom-video-play-unsupported` | no plan works (no FFmpeg, or FFmpeg can't read it); offer Get FFmpeg and Open in default app |
| `bloom-ffmpeg-missing` | the `formats` part needs FFmpeg and none is found |
| `bloom-ffmpeg-failed` | FFmpeg exited with an error; the last stderr lines are shown under **Details** |
| `bloom-transcode-too-slow` | the machine can't keep up even at 720p; offer Open in default app |
| `bloom-walk-permission-denied` | a subfolder can't be read; its section shows a notice |
