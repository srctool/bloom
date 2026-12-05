---
tags: [bloom, overview]
status: seedling
---
<!-- Generated from the Bloom design notes by scripts/sync-design-docs.py. Edit the notes, not this file. -->

# Bloom

> [!NOTE]
> **One sentence**
> **Bloom** is Croft's media sprout: it opens any folder and shows every image, video and audio file in it, grouped by folder and sorted by name, as a **grid** or a **carousel**, and plays **any format** the user throws at it.

> [!NOTE]
> **Status**
> Design ready for development. Built alongside everything else; joins whenever ready after L2 and gates nothing (Croft ADR-55). Repository: `srctool/bloom`, MPL-2.0. Summary in Croft: Bloom. Mockup: [Bloom page](https://claude.ai/artifact/K9JfSHbLPCuiBt3TVjUdpJ#page-bloom).

## Scope

| In (1.0) | In 1.1: any format (BL-5) | Later | Out |
|---|---|---|---|
| any folder with subfolders; sections by folder in path order; natural name sort; grid with sizes; carousel with filmstrip across folders; playback of what the webview plays; info panel; opener | every video and audio format through FFmpeg (remux or live transcode), audio files, subtitle and audio tracks, every image format (HEIC, RAW, TIFF, PSD, JXL, EXR…) | integrations with Greenhouse, Farmhand, Bale (1.2); Finder and Explorer action (1.3); pin-one-image companion; EXIF; other sort orders; Graft image diffs | editing images or videos; saving converted copies |

## Doc set

| Note | Holds |
|---|---|
| [Requirements](01%20-%20Requirements.md) | stories, FR and NFR, acceptance checks |
| [Architecture](02%20-%20Architecture.md) | sidecar (walk, sort, thumbnails), views, cache |
| [Protocol](03%20-%20Protocol.md) | methods, events, thumbnail and media streams |
| [UI Specification](04%20-%20UI%20Specification.md) | grid, carousel, states, keys |
| [Development](05%20-%20Development.md) | repository, generated fixtures, tests |
| [Roadmap](06%20-%20Roadmap.md) | M0–M4 |
| [Decisions](07%20-%20Decisions.md) | Bloom's own ADRs |

## Done when (1.0)

- [ ] 10,000 images in nested folders scroll smoothly, thumbnails cached across restarts.
- [ ] The carousel moves through every item across folders with the arrow keys and plays MP4 on all three OSes.
- [ ] A Greenhouse screenshot appears without a refresh.
- [ ] An MKV with HEVC video, a FLAC file and a Canon RAW photo all play or show on macOS, Windows and Linux (1.1).
