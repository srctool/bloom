# Bloom

Bloom is [Croft](https://github.com/srctool/croft)'s media sprout. It opens any folder and shows every image, video and audio file in it, grouped by folder and sorted by name, as a **grid** or a **carousel**, and plays any format: what the webview can't play, Bloom remuxes or transcodes live through FFmpeg.

> **Status:** M0 Setup. Nothing runs yet. Bloom builds against Croft's plugin API v0 and runs on the fake host (`sprout dev --browser`) until Croft's L2.

- Design: [`docs/design/`](docs/design/00%20-%20Overview.md) (mirrored from the author's notes)
- Plan: [`plans/`](plans/) and the [Bloom board](https://github.com/orgs/srctool/projects)
- How to contribute: [`CONTRIBUTING.md`](CONTRIBUTING.md); instructions for coding agents: [`AGENTS.md`](AGENTS.md)

## Layout

| Path | Holds |
|---|---|
| `sprout.toml` | the manifest: parts, permissions, openers, system action |
| `crates/bloom-core` | walk, natural sort, index, thumbnails, decoding, play plans, FFmpeg, cache |
| `crates/bloom-sidecar` | JSON-RPC over stdio |
| `views/` | `folders`, `gallery`, `viewer`, and `shared` code |
| `protocol/` | methods and events (TypeScript) and their JSON Schemas |
| `tests/` | fixtures, end-to-end and in-Croft tests |

## License

[MPL-2.0](LICENSE). The names and icons are covered by [`TRADEMARKS.md`](TRADEMARKS.md).
