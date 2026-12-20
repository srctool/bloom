# Changelog

All notable changes to Bloom. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow SemVer.

## Unreleased

- Repository scaffold (M0-1).
- Picture in picture works for videos: the video part now asks for the `ui.pictureInPicture` permission, and Croft will ask again on update. The button is hidden where the window can't do it. Bloom now needs Croft 0.5 (plugin API `^0.5`).
