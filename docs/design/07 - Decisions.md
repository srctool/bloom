---
tags: [bloom, decisions]
status: seedling
---
<!-- Generated from the Bloom design notes by scripts/sync-design-docs.py. Edit the notes, not this file. -->

# 07 - Decisions

Croft-level: ADR-55 (Bloom), ADR-57 (system actions) in Croft's log.

### BL-1 Thumbnails in the sidecar, cached outside the project (Accepted 2026-11-29)
- **Decision:** a Rust thumbnailer with a bounded, content-keyed cache in the sprout's cache folder.
- **Consequences:** fast reopen; nothing written into the user's folders.

### BL-2 Full media through the host's streaming URL (Accepted 2026-11-29)
- **Decision:** the viewer loads full images and videos from a host URL with range support, not through RPC.
- **Consequences:** videos seek; no copies; needs the host to offer per-sprout streaming URLs (L2).

### BL-3 Natural, case-insensitive name order within folders; folders by path (Accepted 2026-11-29)
- **Decision:** the order users asked for; other sort orders later.
- **Consequences:** the grid and the carousel share one order.

### BL-4 Play only what the webview can (Superseded by BL-5, 2026-12-05)
- **Decision:** no bundled codecs; unsupported files offer Open in default app.
- **Consequences:** small sprout; MOV/HEVC limited to macOS for now.

### BL-5 Play any format through FFmpeg as a separate program (Accepted 2026-12-05)
- **Context:** the user wants Bloom to play any media format. Webviews play only a few (MP4/H.264, WebM; HEVC and MOV on macOS), and differ by OS. A native player (mpv, VLC) can't draw inside a sandboxed sprout view.
- **Decision:**
  - A `formats` part plays every format FFmpeg reads, with three plans per file: **direct** (the webview plays it), **remux** (only the container is unsupported: copy the streams into fragmented MP4) and **live transcode** (H.264/AAC with a hardware encoder when present, HDR tone-mapped). Output reaches the viewer as a stream and plays through Media Source Extensions.
  - FFmpeg runs as a **separate process** through the host's `process` API; it's never linked into the sidecar. It comes from the system or from **Get FFmpeg**: a pinned, checksum-verified LGPL build downloaded when the user asks.
  - The same part adds audio files, audio and subtitle tracks, and images beyond the webview (HEIC, RAW, TIFF, PSD, JPEG XL, EXR), using Rust crates first and FFmpeg as the fallback.
- **Consequences:** Bloom stays small and srctool distributes no codecs; the first unsupported file needs FFmpeg (one click); transcoding uses CPU or GPU while playing; needs the host's `streams` and `process` (L2); a Media Source Extensions spike on all three webviews comes first in M2. Saving converted copies stays out of scope.
