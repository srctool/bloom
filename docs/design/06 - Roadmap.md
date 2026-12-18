---
tags: [bloom, roadmap]
status: seedling
---
<!-- Generated from the Bloom design notes by scripts/sync-design-docs.py. Edit the notes, not this file. -->

# 06 - Roadmap

Bloom has no fixed Croft milestone: it joins whenever it's ready after L2 (Croft ADR-55).

| Milestone | Content | Needs from Croft | Version | Done when |
|---|---|---|---|---|
| **M0 Setup** | repo; walker, natural sort, thumbnails, cache with benchmarks | fake host with streams | — | 10,000 thumbnails cached in under 60 s on the reference machine |
| **M1 Gallery** | grid, sections, folders list, filters, carousel, video, info, context menu, opener | L2 file streaming URL with ranges | **1.0** | AC-1–AC-4 |
| **M2 Any format** | every video and audio format through FFmpeg (direct, remux, live transcode), audio files, tracks and subtitles, every image format, Get FFmpeg | L2 `process` and `streams` | 1.1 | AC-7–AC-12 |
| **M3 Integrations** | Greenhouse captures live; Send to Farmhand | ADR-53 | 1.2 | AC-5 |
| **M4 System action** | Open in Bloom from Finder and Explorer | ADR-57 (with signed Croft) | 1.3 | AC-6 |
| Later | pin-one-image companion; EXIF; date and size sorting; media inside archives through Bale; Graft image diffs; Bloom on a phone streaming from a laptop (Croft R3) | | | |

## M0 work items

| # | Work item | FR |
|---|---|---|
| M0-1 | Repository from the template, CI, design docs mirrored | — |
| M0-2 | `bloom-core::walk`: walker and media detection (extension and magic bytes) | FR-1 |
| M0-3 | `bloom-core::sort`: natural sort key | FR-3 |
| M0-4 | `bloom-core::thumbs` and `cache`: decode, resize, content-keyed LRU cache | FR-4, NFR-3 |
| M0-5 | Fixtures, the 10,000-image generator and benchmarks | NFR-1 |

## M1 work items

| # | Work item | FR |
|---|---|---|
| M1-1 | Sidecar: index, `bloom.open`, `bloom.items`, progress events | FR-1 |
| M1-2 | Sections in path order | FR-2 |
| M1-3 | Thumbnail streams with the priority queue | FR-4, NFR-1 |
| M1-4 | Virtualized grid with headers and size slider | FR-4, FR-5 |
| M1-5 | Folder tree with counts: peek, dock, filter | FR-6 |
| M1-6 | Filters | FR-7 |
| M1-7 | Carousel, filmstrip, zoom, full screen | FR-8 |
| M1-8 | Video player and unsupported handling | FR-9 |
| M1-9 | Info panel | FR-10 |
| M1-10 | Watching and incremental updates | FR-11 |
| M1-11 | Context menu and opener | FR-12, FR-13 |

## M2 work items

| # | Work item | FR |
|---|---|---|
| M2-1 | Find FFmpeg; Get FFmpeg (pinned builds, checksums); Settings › Bloom › Formats | FR-17 |
| M2-2 | Probe and the play plan against the webview's capabilities | FR-16 |
| M2-3 | Remux to fragmented MP4 over a stream; seek | FR-16 |
| M2-4 | Live transcode: hardware encoders, HDR tone mapping, quality fallback | FR-16, NFR-7, NFR-8 |
| M2-5 | Media Source Extensions player in the viewer | FR-9, FR-16 |
| M2-6 | Audio files: detection, tiles with cover art or waveform, player | FR-18 |
| M2-7 | Audio tracks and subtitles | FR-19 |
| M2-8 | Images beyond the webview: HEIC, RAW, TIFF, PSD, JXL, EXR | FR-20 |
| M2-9 | Video and audio thumbnails through FFmpeg where the OS can't | FR-4 |

## M3 and M4 work items

| # | Work item | FR |
|---|---|---|
| M3-1 | Greenhouse captures as a live section | FR-15, FR-11 |
| M3-2 | Send to Farmhand | FR-15 |
| M4-1 | System action Open in Bloom in Finder and File Explorer | FR-14 |

## Risks

| Risk | Mitigation |
|---|---|
| Video codecs differ by webview | the play plan (BL-5): direct, remux or transcode; Open in default app when nothing works |
| Live transcoding is too slow on older machines | hardware encoders first; drop to 1080p, then 720p; `bloom-transcode-too-slow` |
| Media Source Extensions differ by webview | a spike in M2 on WebKit (macOS), WebView2 and WebKitGTK before the player is built |
| FFmpeg builds and patents | Bloom never ships FFmpeg; it runs the system's or downloads a pinned LGPL build on request |
| HEIC and video frames need OS APIs per platform | small platform modules in `bloom-core::thumbs`; placeholder when unavailable |
| Memory with huge images | decode with downscaling; cap concurrent decodes |
