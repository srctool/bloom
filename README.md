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

## Running the views in Croft's fake host

```bash
cargo install --locked --git https://github.com/srctool/croft --tag v0.2.0 sprout-cli
mkdir -p ~/.croft-dev-assets
curl -L https://github.com/srctool/croft/releases/download/v0.2.0/sprout-dev-assets-0.2.0.tgz | tar xz -C ~/.croft-dev-assets
pnpm install && pnpm -r build
mkdir -p bin && cargo build -p bloom-sidecar && cp target/debug/bloom-sidecar bin/
BLOOM_DEV_PROJECT="$PWD/tests/fixtures/media" sprout dev --browser . --assets ~/.croft-dev-assets
```

The grid shows the media the sidecar finds in `BLOOM_DEV_PROJECT`: plugin API v0 can't yet tell a sidecar the project's folder. The fake host shows one view at a time; add `--view folders` for the folders list, or `--view viewer` for the carousel.
