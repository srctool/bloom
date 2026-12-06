# Progress ledger

One line per state change; `Ruling:` lines record decisions taken while building (`what — why — cost if wrong`).

- 2026-12-05 — M0-1: repository scaffolded (Cargo and pnpm workspaces, core module stubs, sidecar stub, view and protocol packages, manifest, CI, design docs synced). `plans/M0.md` drafted, waiting for review.
- Ruling: the sidecar doesn't depend on `srctool-sprout` yet — Croft hasn't published plugin API v0 (Croft L0-7) — cost if wrong: none, the dependency is added when v0 is tagged.
- Ruling: views build with `tsc` only until Lit, Camouflage Web and Vite are needed in M1 — no UI in M0 — cost if wrong: none.
- 2026-12-06 — Workflow: AGENTS.md §3 follows Croft's git model: a worktree per task under `.worktree/`, task PRs squash-merged into `milestone/m<n>`, milestones merged into `develop` (the default branch, where work is tested), `main` only for published releases; cards moved by hand. `.worktree/` git-ignored; CI runs on pushes to `main`, `develop` and `milestone/**`; the DCO check reads the PR's own commits.
