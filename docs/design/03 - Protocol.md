---
tags: [bloom, protocol]
status: seedling
---
<!-- Generated from the Bloom design notes by scripts/sync-design-docs.py. Edit the notes, not this file. -->

# 03 - Protocol

## Methods

| Method | Request | Result |
|---|---|---|
| `bloom.open` | `{ root, filter?: "all"\|"images"\|"videos"\|"audio", nameFilter? }` | `{ indexId, sections: [{ path, count }], total }` (items stream in) |
| `bloom.items` | `{ indexId, from, count }` | `{ items: [{ id, section, name, kind: "image"\|"video"\|"audio", width?, height?, durationMs?, size, mtime }] }` |
| `bloom.thumbs` | `{ indexId, ids: [id], size: 1..5 }` | `{ streamId }` (WebP blobs keyed by id, in priority order) |
| `bloom.thumbs.cancel` | `{ streamId }` | `{}` |
| `bloom.media` | `{ id }` | `{ url }` (host streaming URL with range support) |
| `bloom.info` | `{ id }` | `{ name, folder, size, width, height, durationMs, codec, created, modified }` |
| `bloom.position` | `{ indexId, id }` | `{ index }` (for jumping from the side list or an opener) |
| `bloom.play` | `{ id, caps: { mime: [string], mse: [string] }, at?, audioTrack?, subtitle? }` | `{ playId, plan: "direct"\|"remux"\|"transcode", url?, streamId?, mime, durationMs, tracks: { audio: [...], subtitles: [...] } }` |
| `bloom.play.seek` | `{ playId, at }` | `{ streamId }` (a new stream from that time) |
| `bloom.play.tracks` | `{ playId, audioTrack?, subtitle? }` | `{ streamId? }` |
| `bloom.play.stop` | `{ playId }` | `{}` |
| `bloom.subtitles` | `{ id, track }` | `{ vtt }` |
| `bloom.image` | `{ id, maxSize? }` | `{ url }` or `{ streamId }` (decoded to PNG or WebP for formats the webview can't show) |
| `bloom.ffmpeg.status` | `{}` | `{ found, path?, version?, source: "system"\|"downloaded"\|"setting", hardware: [string] }` |
| `bloom.ffmpeg.get` | `{}` | `{ jobId }` (download with progress, checksum check, unpack) |
| `bloom.ffmpeg.remove` | `{}` | `{}` |

| Event | Payload |
|---|---|
| `bloom.index.progress` | `{ indexId, found, done }` |
| `bloom.index.changed` | `{ indexId, added: [item], removed: [id], renamed: [{ id, name }] }` |
| `bloom.play.state` | `{ playId, state: "starting"\|"playing"\|"stalled"\|"ended"\|"failed", quality?: "source"\|"1080p"\|"720p", error? }` |
| `bloom.ffmpeg.progress` | `{ jobId, done, total }` |

## Interfaces and integrations

| With | How |
|---|---|
| Any sprout | opener for media extensions → `bloom.position` then carousel |
| Greenhouse | captures folder appears as a section (just a folder in the project) and updates through `fs.changed` |
| Farmhand | context action "Send to Farmhand" → Farmhand's `attach` command with the paths |
| Bale | Bloom asks Bale's `archive` interface for entries when opening media inside an archive (later) |
| Croft | system action `openInBloom` on folders, images and videos (ADR-57) |

## Errors

| Code | Number |
|---|---|
| `bloom-thumb-decode-failed` | -32010 |
| `bloom-video-play-unsupported` | -32011 |
| `bloom-walk-permission-denied` | -32012 |
| `bloom-ffmpeg-missing` | -32013 |
| `bloom-ffmpeg-failed` | -32014 |
| `bloom-transcode-too-slow` | -32015 |
