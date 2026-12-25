# Changelog

All notable changes to Bloom. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow SemVer.

## Unreleased

## 1.1.2

Two carousel fixes, and more portable Linux and Windows builds. There are no new features and no new permissions.

**These files are unsigned.** Croft installs an unsigned sprout after a warning and asks you to confirm it. Check your download against `SHA256SUMS` on the release. Signed releases follow when Croft can sign.

### Needs

- Croft 0.7 or newer (plugin API `^0.7`).

### Changed

- The Linux sidecar is built on Ubuntu 22.04, so it needs glibc 2.35 or newer instead of the newest one.
- The Windows sidecar no longer needs the Visual C++ Redistributable.

### Fixed

- Carousel: the arrow keys work right after you switch folders, without a click (#147).
- Carousel: an arrow key pressed while the folder is updating no longer gets undone, so the picture follows the keys (#148).

## 1.1.1

Bloom now runs on Croft 0.7. Croft 0.7 refuses a sprout that asks for plugin API `^0.6`, so Bloom 1.1.0 would not install there. There are no new features and no new permissions.

**These files are unsigned.** Croft installs an unsigned sprout after a warning and asks you to confirm it. Check your download against `SHA256SUMS` on the release. Signed releases follow when Croft can sign.

### Needs

- Croft 0.7 or newer (plugin API `^0.7`). Bloom 1.1.0 stays the version for Croft 0.6.

### Changed

- Bloom is built against Croft's plugin API 0.7.

## 1.1.0

Bloom plays and shows any format. FFmpeg is a separate program that Bloom finds on your computer or fetches for you; Bloom never bundles it.

**These files are unsigned.** Croft installs an unsigned sprout after a warning and asks you to confirm it. Check your download against `SHA256SUMS` on the release. Signed releases follow when Croft can sign.

### Needs

- Croft 0.6 or newer (plugin API `^0.6`).
- New permissions, so Croft asks again when you update: running `ffmpeg` and `ffprobe` and keeping a copy in Bloom's own storage, and reaching GitHub to download FFmpeg when you ask for it.
- FFmpeg for any file the webview can't play, for subtitles and audio tracks of such files, and for video frames in the grid. Settings has Get FFmpeg, which downloads a build and checks it, and Remove FFmpeg. Without FFmpeg, files the webview can play still play and every other tile keeps its placeholder.

### Added

- Any video plays: Bloom plays the file directly when the webview can, repackages it into a stream when only the container is the problem, and converts it live when the codec is. Hardware encoders are used when they work, HDR is tone-mapped, and quality steps down when the computer can't keep up. Seeking and stopping work on a converted stream.
- Audio files (FLAC, Opus, WMA, APE, AIFF and more) show in the grid and the carousel as tiles with their cover art, or a waveform when they have none, and play in the viewer.
- Audio tracks and subtitles: a Tracks menu in the control bar switches the audio track and shows text subtitles (SRT, ASS) as captions; picture subtitles are burned into a converted stream. The `A` and `S` keys cycle them.
- More image formats: HEIC and HEIF, the preview inside RAW files (CR2, CR3, NEF, ARW, DNG, RAF, ORF and others), multi-page TIFF with a page chooser, PSD, JPEG XL, EXR and HDR.
- Video tiles show a frame and the length, also for MKV, AVI and WMV files the webview can't read, using FFmpeg when it is there. The info panel shows a video's or sound's length, size and codec.

### Notes

- A RAW file with no preview inside it has no picture: full RAW decoding needs a library with a licence Bloom can't take.
- HEIC is decoded in software on every system and limited to 16384 pixels a side.

## 0.2.0

The first release you can download: a `.sprout` file per platform on the GitHub release page (macOS Apple silicon, Windows, Linux x64).

**These files are unsigned.** Croft installs an unsigned sprout after a warning and asks you to confirm it. Check your download against `SHA256SUMS` on the release. Signed releases follow when Croft can sign.

### Needs

- Croft 0.5 or newer (plugin API `^0.5`).
- The video part asks for one new permission, picture in picture, so Croft asks again when you update.

### Added

- Picture in picture works for videos, and its button is hidden where the window can't do it.
- Video full screen works: the button and the `F` key use the window's own full screen and follow it when you leave it with the window's key.

### Fixed

- The carousel opens the folder you were looking at in the grid. Switching between the two layouts no longer shows a stale folder.
- The video control bar's buttons (play, loop, speed, picture in picture, full screen) respond to clicks again.
- A big folder shows its first screen at once: the open folder's own pictures are listed first, then the folders below it fill in. Everything below the folder is still shown.
- Scrolling and searching in a filtered view (Images, Videos, or a name) read only the items they show, so they stay quick on folders with tens of thousands of files.
- The folder tree is back in the carousel, in step with the grid's: hover or focus peeks it, a click or `Ctrl`/`⌘` + `B` docks it, and picking a folder moves the carousel there.
- Thumbnails are kept in Croft's cache folder, one folder per project, and Croft removes them when you uninstall Bloom.
