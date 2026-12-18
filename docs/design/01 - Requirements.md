---
tags: [bloom, requirements]
status: seedling
---
<!-- Generated from the Bloom design notes by scripts/sync-design-docs.py. Edit the notes, not this file. -->

# 01 - Requirements

## User stories

| ID | Story |
|---|---|
| US-1 | As a designer or developer, I open a folder and see every image and video in it at once, grouped by folder. |
| US-2 | As a user, I find things in a predictable order: folders by path, files by name with numbers in order. |
| US-3 | As a user, I open one item large and move through all of them with the arrow keys. |
| US-4 | As a user, I play a video with controls. |
| US-5 | As a developer, a new screenshot from Greenhouse shows up without refreshing. |
| US-6 | As a user, I right-click a folder in Finder and choose Open in Bloom. |
| US-7 | As a developer, I send selected images to Farmhand's prompt. |
| US-8 | As a user, I play any video or audio file I have, whatever its container or codec, without installing a player or converting it first. |
| US-9 | As a photographer or designer, I see HEIC, RAW, TIFF, PSD and other image files like any JPEG. |

## Functional requirements

| ID | Part | Requirement |
|---|---|---|
| FR-1 | gallery | Walk the project (or a folder opened as a project) and its subfolders; include images and videos by extension and by sniffing the header. |
| FR-2 | gallery | One section per folder with media, headed by its path and count; sections in path order, parents before children. |
| FR-3 | gallery | Files in natural name order (`img2` before `img10`), case-insensitive, with ties broken by exact name. |
| FR-4 | gallery | Grid of thumbnails with a size slider (5 steps); video tiles show a play badge and length. |
| FR-5 | gallery | Collapse and expand sections; remembered per project. |
| FR-6 | gallery | Folder tree with counts, drawn by Bloom. Picking a folder filters the grid to it. It takes no space while undocked and peeks as an overlay; see 04 - UI Specification › Folder tree. |
| FR-7 | gallery | Filter: All, Images, Videos; filter by name. |
| FR-8 | viewer | Carousel: fit to window, filmstrip, previous and next across folders in grid order; full screen; zoom (fit, 100%, pinch, ⌘+/⌘−) and pan. |
| FR-9 | video | Play, pause, scrub, volume, loop, speed. Without the `formats` part, a format the webview can't play shows its first frame if possible and **Open in default app**. |
| FR-10 | viewer | Info panel: name, folder, size, dimensions, dates, duration, codec. |
| FR-11 | gallery | Watch the folder: added, removed and renamed files update the grid in place. |
| FR-12 | gallery | Context menu: Reveal, Copy Path, Rename, Move to Trash, Open With ▸. |
| FR-13 | gallery | Opener for media files from any sprout's file tree (opens the carousel). |
| FR-14 | gallery | System action Open in Bloom (Croft ADR-57). |
| FR-15 | gallery | Integrations: Greenhouse captures section; Send to Farmhand; preview media inside archives through Bale. |
| FR-16 | formats | Play **any video format** FFmpeg can read: play directly when the webview can; **remux** to fragmented MP4 when only the container is unsupported; **transcode live** to H.264/AAC (hardware encoder when present, HDR tone-mapped to SDR) when the codec is unsupported. Seeking works in every mode. |
| FR-17 | formats | FFmpeg comes from the system (`PATH` or a chosen file) or **Get FFmpeg**: a pinned, checksum-verified LGPL build downloaded on request into Bloom's data folder; version shown in Settings › Bloom; Remove. |
| FR-18 | formats | **Audio files** (MP3, AAC, FLAC, ALAC, Opus, Vorbis, WAV, AIFF, WMA, …) appear as tiles with cover art or a waveform and play in the carousel; the filter gains **Audio**. |
| FR-19 | formats | Pick the audio track and subtitles; text subtitles (SRT, ASS, embedded MKV and MP4 text) shown as WebVTT; image subtitles (PGS, VobSub) burned in when transcoding. |
| FR-20 | formats | **Any image format**: HEIC/HEIF, RAW (CR2, CR3, NEF, ARW, RAF, ORF, DNG: the embedded preview first, full decode on zoom), TIFF (multi-page), PSD (composite), JPEG XL, OpenEXR and Radiance HDR (tone-mapped), BMP, ICO, TGA; shown in the grid and the carousel like native images. |

## Non-functional requirements

| ID | Requirement |
|---|---|
| NFR-1 | First thumbnails within 500 ms of opening a folder of 10,000 images; the grid usable while the rest are made. |
| NFR-2 | Scrolling at 60 fps through 10,000 items (only visible tiles in the DOM). |
| NFR-3 | Thumbnail cache outside the project, bounded (default 1 GB, LRU), reused across restarts. |
| NFR-4 | Next and previous images in the carousel preloaded; switching under 100 ms for images under 20 MP. |
| NFR-5 | Memory: views under 150 MB with 10,000 items; sidecar under 80 MB. |
| NFR-6 | Read-only except Rename and Move to Trash through the host. |
| NFR-7 | Playback starts within 1 s for a remux and 2 s for a 1080p transcode; a seek resumes within 1.5 s. |
| NFR-8 | One FFmpeg process per playing item; it stops when playback stops, the item changes or Bloom is frozen. Transcodes above what the machine keeps up with drop to 1080p, then 720p. |
| NFR-9 | No converted file is written to the project; transcoded data lives only in the stream and a bounded buffer. |

## Acceptance checks

| ID | Check | Milestone |
|---|---|---|
| AC-1 | A folder tree opens as sections in path order; files in natural order. | M1 |
| AC-2 | 10,000 images scroll smoothly; restart reuses the thumbnails. | M1 |
| AC-3 | Arrow keys move across folders in the carousel; `Esc` returns to the same place in the grid. | M1 |
| AC-4 | MP4 plays on macOS, Windows and Linux; an unsupported file offers Open in default app. | M1 |
| AC-5 | A Greenhouse screenshot appears in its section without a refresh. | M3 |
| AC-7 | An MKV (H.264, AAC) plays and seeks on macOS, Windows and Linux through a remux. | M2 |
| AC-8 | An HEVC 10-bit HDR file and an AVI (MPEG-4 Part 2) play on Windows and Linux through a live transcode, with seeking. | M2 |
| AC-9 | FLAC, Opus and WMA files show as tiles and play. | M2 |
| AC-10 | An MKV with two audio tracks and SRT subtitles switches track and shows subtitles. | M2 |
| AC-11 | HEIC, CR3, NEF, TIFF, PSD and JXL files have thumbnails and open in the carousel on all three OSes. | M2 |
| AC-12 | Without FFmpeg, an unsupported video offers **Get FFmpeg** and **Open in default app**; after Get FFmpeg it plays. | M2 |
| AC-6 | Open in Bloom from Finder opens the folder in Bloom. | M4 |
