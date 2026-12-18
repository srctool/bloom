---
tags: [bloom, ui]
status: seedling
---
<!-- Generated from the Bloom design notes by scripts/sync-design-docs.py. Edit the notes, not this file. -->

# 04 - UI Specification

Mockup: [Bloom page](https://claude.ai/artifact/K9JfSHbLPCuiBt3TVjUdpJ#page-bloom) (BloomGrid, BloomCarousel).

## Screens

| ID | Screen | Area | Mockup | FR |
|---|---|---|---|---|
| B1 | **Grid** with sections, toolbar (Grid/Carousel, filter, name filter, size) | main | BloomGrid | FR-2–FR-7 |
| B2 | **Folder tree** with counts: docked, or peeking as an overlay | side when docked; over the main view when peeking | BloomGrid | FR-6 |
| B3 | **Carousel** with filmstrip | main | BloomCarousel | FR-8 |
| B4 | **Video** playing in the carousel | main | BloomCarousel | FR-9 |
| B5 | **Info** panel | right of the carousel | — | FR-10 |
| B6 | **Full screen** | window | — | FR-8 |
| B7 | **Audio** playing in the carousel: cover art or waveform, controls | main | — | FR-18 |
| B8 | **Tracks** menu: audio track, subtitles; a quality chip (Source, 1080p, 720p) when transcoding | over the video controls | — | FR-19, NFR-8 |
| B9 | **Get FFmpeg** card in the player, and Settings › Bloom › Formats (source, version, hardware encoders, Get, Remove) | main, settings | — | FR-17 |

## States

| Screen | Loading | Empty | Error |
|---|---|---|---|
| B1 | sections appear as found; tiles show a neutral square until their thumbnail arrives | "No images or videos in this folder." | a section that can't be read: notice in its header |
| B3 | spinner over the last image for slow loads (>300 ms) | — | corrupt image: placeholder with name and **Reveal** |
| B4 | buffering indicator; "Converting…" under it while a transcode starts | — | no FFmpeg: first frame (if any) + "This format needs FFmpeg." + **Get FFmpeg** + **Open in default app**; FFmpeg failed: "Couldn't play this file." + **Details** + **Open in default app** |
| B9 | download progress | — | download or checksum failed: "Couldn't get FFmpeg." + **Retry** |
| B2 | counts appear as folders are found | "No folders with media." | a folder that can't be read: notice on its row |

## Folder tree

Bloom draws its own tree (Croft ADR-70, proposed); the host only gives the side panel and its divider.

- **No rail.** While undocked the tree takes no space; the grid or carousel uses the full width.
- **Toggle.** A button beside the Grid/Carousel group in the toolbar.
- **Peek.** Hovering the toggle opens the tree as an overlay over the main view after about 250 ms. It closes about 300 ms after the pointer leaves the toggle and the tree. It pushes nothing aside.
- **Click.** Clicking the toggle opens the tree at once and docks it; clicking again undocks it.
- **Picking a folder.** While the tree is only peeking, picking a folder filters the grid and hides the tree. While docked, the tree stays.
- **Keyboard.** A shortcut does what a click does: it docks or undocks. The key is not chosen yet.
- **Width.** Docked, the width is dragged with the side divider (Croft L2-16, croft#132). Width is remembered.
- **Remembered.** Docked or undocked is remembered, per project.
- **Narrow window.** The tree is peek-only: a click opens it as an overlay and does not dock it. The width where this starts is chosen in the M1-5 plan.

| State | Takes space | How it closes |
|---|---|---|
| Undocked, closed | none | — |
| Peeking | none (overlay) | pointer leaves (300 ms); picking a folder; `Esc` |
| Docked | the side panel | toggle, shortcut |

## Keyboard

| Key | Grid | Carousel |
|---|---|---|
| arrows | move selection | `←` `→` previous, next (across folders) |
| `Space`, `Enter` | open in carousel | play or pause video |
| `Esc` | clear selection | back to the grid at the same item |
| `F` | — | full screen |
| `0` / `1` / `⌘+` `⌘−` | — | fit / 100% / zoom |
| `⌘I` | info | info |
| `A` / `S` | — | next audio track / next subtitle |
| `⌘⌫` | Move to Trash (asks) | Move to Trash (asks) |
| folder tree shortcut (not chosen) | dock or undock the tree | dock or undock the tree |

## App menu

**Bloom** menu: Grid, Carousel, ―, Folder Tree, Filter ▸, Thumbnail Size ▸, ―, Show Info, Full Screen, Audio Track ▸, Subtitles ▸, ―, Send to Farmhand.

## Accessibility

The folder tree is a `tree` role with arrow-key navigation. The toggle is a button with `aria-expanded`; a peek opens on focus as well as on hover, so it is reachable by keyboard.

Grid as a `grid` role with row and column navigation; each tile labelled "name, folder, size or duration"; the carousel announces "n of total, name"; video controls are native and labelled.
