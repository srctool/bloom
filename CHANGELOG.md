# Changelog

All notable changes to Bloom. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow SemVer.

## Unreleased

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
