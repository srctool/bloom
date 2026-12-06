# Tests

| Folder | Holds |
|---|---|
| `fixtures/media/` | small CC0 images in every thumbnailed format, a WAV, and corrupt files, made by `cargo run -p bloom-core --example gen_fixtures`; video and other formats come with playback (M1, M2) |
| `fixtures/large/` | 10,000 images in nested folders with a fixed seed, not committed: `pnpm gen:large` (`crates/bloom-core/examples/gen_large.rs`), then `cargo bench -p bloom-core` |
| `fixtures/formats/` | the script that makes short clips in every container and codec pair with the local FFmpeg (`pnpm gen:formats`, M2) |
| `e2e/` | Playwright against the fake host |
| `croft/` | smoke tests inside a real Croft |

See `docs/design/05 - Development.md` and Croft's Sprout Development › Testing.
