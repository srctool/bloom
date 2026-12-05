# Tests

| Folder | Holds |
|---|---|
| `fixtures/media/` | small CC0 images, videos and audio in every supported format, plus corrupt ones (M0-5) |
| `fixtures/gen/` | the script that builds 10,000 images in nested folders with a fixed seed (`pnpm gen:large`, M0-5) |
| `fixtures/formats/` | the script that makes short clips in every container and codec pair with the local FFmpeg (`pnpm gen:formats`, M2) |
| `e2e/` | Playwright against the fake host |
| `croft/` | smoke tests inside a real Croft |

See `docs/design/05 - Development.md` and Croft's Sprout Development › Testing.
