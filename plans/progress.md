# Progress ledger

One line per state change; `Ruling:` lines record decisions taken while building (`what — why — cost if wrong`).

- 2026-12-05 — M0-1: repository scaffolded (Cargo and pnpm workspaces, core module stubs, sidecar stub, view and protocol packages, manifest, CI, design docs synced). `plans/M0.md` drafted, waiting for review.
- Ruling: the sidecar doesn't depend on `srctool-sprout` yet — Croft hasn't published plugin API v0 (Croft L0-7) — cost if wrong: none, the dependency is added when v0 is tagged.
- Ruling: views build with `tsc` only until Lit, Camouflage Web and Vite are needed in M1 — no UI in M0 — cost if wrong: none.
- 2026-12-06 — Workflow: AGENTS.md §3 follows Croft's git model: a worktree per task under `.worktree/`, task PRs squash-merged into `milestone/m<n>`, milestones merged into `develop` (the default branch, where work is tested), `main` only for published releases; cards moved by hand. `.worktree/` git-ignored; CI runs on pushes to `main`, `develop` and `milestone/**`; the DCO check reads the PR's own commits.
- 2026-12-06 — M0 plan approved by the user, with changes: sniff only unknown extensions, detect every opener format (image, video, audio), images-only thumbnails in M0, lossy WebP, a named reference machine, 100k-file test nightly, `deny.toml`, the generator as a Rust example, a nightly job.
- Ruling: known media extensions are trusted and known non-media ones skipped without reading; only no or unknown extensions are sniffed (64 bytes) — reading every header of 100k files is too slow for NFR-1 — cost if wrong: a mislabelled file shows as a broken tile.
- Ruling: video first frames through the OS move from M0-4 to M1-3 — they need platform APIs and `unsafe` (the workspace forbids it) and nothing in M0 shows them — cost if wrong: M1-3 grows.
- Ruling: M0 doesn't wait for Croft's fake host, though the Roadmap lists it for M0 — no M0 task touches the sidecar or views — cost if wrong: none.
- Ruling: the reference machine for "10,000 thumbnails under 60 s" is the author's Apple-silicon Mac; CI reports its own time without gating — CI runners vary too much — cost if wrong: a slow regression shows up late.
