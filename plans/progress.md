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
- 2026-12-06 — M0-2 started (#2 In Progress); M0-1 (#1) closed as done and ticked in #6 after the plan's approval.
- 2026-12-06 — M0-2: `bloom-core::walk` walks with `ignore` and detects media by extension and magic bytes (image, video, audio; every opener format). Problems below the root are collected as issues, not errors. 100k files walked in 2.4 s (release, Apple silicon). `deny.toml` and a CI licence job added. PR open.
- Ruling: licences checked — `ignore`, `globset`, `memchr`, `aho-corasick`, `walkdir`, `same-file` (Unlicense OR MIT, used under MIT); `thiserror`, `regex-*`, `bstr`, `crossbeam-*`, `log`, `proc-macro2`, `quote`, `syn`, `tempfile` (MIT OR Apache-2.0) — all allowed — cost if wrong: replacing a crate.
- Ruling: `unicode-ident` is `(MIT OR Apache-2.0) AND Unicode-3.0`; `deny.toml` allows Unicode-3.0 for that crate only — every proc-macro needs it, including `thiserror`, which §6 requires; Unicode-3.0 is permissive and notice-only; the user approved the exception on 2026-12-06 — cost if wrong: drop `thiserror` and write error impls by hand.
- Ruling: `.ts` and `.hdr` are sniffed, not trusted — TypeScript files would otherwise show up as videos — cost if wrong: one header read per `.ts` file.
- Ruling: the sniff reads up to 512 bytes, not the plan's 64 — MPEG-TS needs two 188-byte packets to tell it from text; one read either way — cost if wrong: none.
- Ruling: walk defaults: follow `.gitignore` on, hidden off, follow links off (symlinks skipped) — a link can lead outside the project, which the host's `fs` permission doesn't cover — cost if wrong: linked folders don't show until the setting is added.
- Ruling: "follow `.gitignore`" also applies `.git/info/exclude` and the global gitignore, in plain folders too (`require_git(false)`); ripgrep's `.ignore` files are not read; `.git` is never walked — that's what a user means by the setting — cost if wrong: a file hidden or shown against expectation.
- 2026-12-06 — Croft released plugin API v0 (tag `v0.1.0`). The sidecar now runs on `srctool-sprout` and answers the handshake and shutdown; Bloom's methods come in M1-1. This closes the M0-1 Ruling about adding the dependency once v0 is tagged.
- Ruling: `croft-protocol` and `srctool-sprout` come from git tag `v0.1.0` (Apache-2.0), and `deny.toml` allows that one git source — Croft doesn't publish to crates.io before 1.0 — cost if wrong: none, the source moves to crates.io when Croft does.
- Ruling: new transitive dependencies (`tokio`, `tokio-util`, `futures-util`, `serde`, `serde_json`, `semver`, `bytes` and their dependencies) are MIT or MIT OR Apache-2.0 — `cargo deny check licenses` passes — cost if wrong: replacing a crate.
- Ruling: the views stay on `tsc` without `@srctool/sprout` or the fake host until M1 — nothing in M0 runs a view — cost if wrong: none.
- 2026-12-07 — #34, #35 and #36 squash-merged into `milestone/m0`. M0-2 done: #2 closed, card Done, ticked in #6 (by hand: `Closes` only acts on the default branch).
- 2026-12-07 — M0-3 started (#3 In Progress). `bloom-core::sort`: `NameKey` (FR-3) and `FolderKey` (FR-2). PR open.
- Ruling: `unicode-normalization` is `(MIT OR Apache-2.0) AND Unicode-3.0`; `deny.toml` allows Unicode-3.0 for that crate too — the design asks for NFC; approved by the user on 2026-12-07 — cost if wrong: names in NFD sort apart. `tinyvec` (Zlib OR Apache-2.0 OR MIT) is used under MIT.
- Ruling: the stem is compared before the extension — `photo.jpg` should come before `photo 2.jpg` and `photo-edit.jpg` — cost if wrong: the order of some variants.
- Ruling: case folding is std's uppercase then lowercase, not a case-folding crate, and only ASCII digits count as numbers — no extra dependency for rare cases — cost if wrong: a few non-Latin names out of order.
- Ruling: no locale collation: after folding, characters compare by code point (`é` after `z`) — the design asks for natural, case-insensitive order only, and collation needs ICU — cost if wrong: add collation, changing the order of accented names.
- Ruling: folder paths compare folder by folder, so a parent's subtree stays together — FR-2's "parents before children" — cost if wrong: none.
