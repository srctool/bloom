# Bloom: instructions for coding agents

Bloom is a **Croft sprout**: sandboxed web views (Lit, Camouflage Web) plus a Rust sidecar speaking JSON-RPC over stdio. It shows every image, video and audio file in a folder as a grid or a carousel and plays any format (FFmpeg as a separate program, BL-5).

These instructions apply to every agent (Claude Code, Cursor, Copilot, …) and to people.

## 1. Design docs are the source of truth

The design is written **before** code, in the author's notes, and mirrored into [`docs/design/`](docs/design/00%20-%20Overview.md) by `scripts/sync-design-docs.py`. **Read them there; never edit `docs/design/` by hand.** If they're missing or out of date, say so and stop.

Before any task, read:
1. `00 - Overview.md`: scope and Done-when.
2. `07 - Decisions.md`: Bloom's ADRs (BL-n). **Accepted ones are binding.**
3. `06 - Roadmap.md`: what belongs to the current milestone and its numbered work items.
4. `01 - Requirements.md` (US, FR, NFR, AC ids), `02 - Architecture.md`, `03 - Protocol.md`, `04 - UI Specification.md`, `05 - Development.md`.
5. Croft's shared rules for every sprout: Sprout Development › Lifecycle, Repository Template, Conventions, Testing, CI and Release (in `srctool/croft`, `docs/design/04 - Sprout Development/`).

Rules:
- **Docs win over code.** If code disagrees with a note, the note is right unless you've found a real problem in it.
- **Gaps:** small ones become a *Ruling* in the ledger (§3); anything that changes the protocol, a BL decision or the manifest's permissions, stop and ask.
- **Don't build ahead.** Only the current milestone's plan.

## 2. Architecture rules

| Rule | Source |
|---|---|
| Views never touch the OS; they go through the plugin API. No network in views | Croft ADR-18 |
| `bloom-core` is a plain library: no protocol, no async runtime required | Repository Template |
| Nothing is written into the user's folders except Rename and Move to Trash through the host | NFR-6, NFR-9 |
| Thumbnails cached outside the project, bounded | BL-1 |
| Full media through the host's streaming URL; converted media through a stream | BL-2, BL-5 |
| FFmpeg runs as a separate process through the host's `process` API; never linked or bundled | BL-5 |
| Error codes `bloom-<area>-<what>` with the numbers in the Protocol note | Protocol |

## 3. How work is executed

Croft's git model applies to every sprout; the wording follows `srctool/croft`'s `AGENTS.md` §3.

1. **One plan per milestone** in `plans/<milestone>.md` (M0 first), from the Roadmap's work items: tasks, source notes, files, tests, *Done when*. A plan is reviewed before coding.
2. **One task at a time:** read its notes, write tests first where it makes sense, implement, run the checks (§5), update `plans/progress.md`, open the PR (6), clean up after the merge (7), then **stop and report** (what changed, real test output, rulings, the PR link, what's next).
3. **Ledger** `plans/progress.md`: one line per state change, plus `Ruling:` lines (`what — why — cost if wrong`).
4. **Worktrees:** every task runs in its **own git worktree** on its own branch, cut from the **milestone branch** (`milestone/m<n>`, see 8), **inside the repository** under `.worktree/` (ignored by git): `git worktree add -b <type>/<task-id>-<slug> .worktree/<task-id>-<slug> origin/milestone/m<n>`. Never outside the repository. Nothing is edited or committed in the main checkout, and nothing is committed directly to `milestone/*`, `develop` or `main`.
5. **Commits** on the task's branch: Conventional Commits, `git commit -s`, one per task unless asked otherwise.
6. **Pull requests:** when the task is done and the checks pass, push the branch and open a **pull request to the milestone branch**: what changed, real test output, rulings, `Closes #<issue>`. The user reviews and merges.
7. **Clean up after every merge:** as soon as a PR is merged, remove its worktree (`git worktree remove <path>`), delete its local and remote branch, and bring the local copy of the branch it merged into up to date (`git fetch`, then fast-forward; the main checkout stays on `develop`). No merged worktree is left behind.
8. **Branches:** the milestone branch is where the work happens, `develop` is where it's tested, and `main` changes only when a release is published. One line of history per level, nothing stacked.
   - **`milestone/m<n>`**, *where the work happens*: cut from `develop` when the milestone starts. Task branches are cut from it, and their PRs go into it and are **squash-merged**, so it has one commit per task. Don't build a task branch on another unmerged task branch; wait for the merge and cut from the milestone branch. Fixes outside the Roadmap's work items (CI, rules) go here like a task.
   - **`develop`**, *where the work is tested*: the default branch, with the full history. When every task of the milestone is done, one PR merges the milestone branch into `develop` with a **merge commit**, so `develop`'s first-parent history is one merge per milestone; then the milestone branch is deleted. CI, dev builds and release dry runs run on `develop`.
   - **`main`**, *changes only when a release is published*: to publish, one PR merges `develop` into `main` with a **merge commit**, and the release tag (e.g. `v1.0.0`) goes on that merge commit. Then `develop` is fast-forwarded to `main`, so `develop` always contains `main` and the two never drift apart. `main`'s first-parent history is one merge per published release. Finishing a milestone doesn't by itself touch `main`.
   - Milestone branches are merged into `develop`, and `main` is updated, only on the user's go-ahead.
9. **GitHub project cards are moved by hand** (the board's automations are off). Tasks are issues in the milestone (M0…M4) and on the srctool **Bloom** project (#12):
   - task started → its card to **In Progress**;
   - PR opened → the card stays In Progress, the PR says `Closes #<issue>`;
   - PR merged → the card to **Done**, the issue closed, and its box ticked in the milestone's parent issue (M0 #6, M1 #18, M2 #28, M3 #31, M4 #33), edited with a script rather than shell substitution, since `[ ]` is a glob;
   - every task of a milestone done → the parent issue closed and its card to **Done**; the next milestone's tasks move from **Backlog** to **Todo**.

## 4. Testing rules

- Tests named after the requirement they cover (`FR-3 natural order …`).
- No network in unit tests; temp directories for anything on disk; generated media, never personal files.
- Play plans and FFmpeg arguments are table-driven and golden-tested; tests that need FFmpeg are skipped with a clear message when it's missing locally, and always run in CI.

## 5. Commands

| Task | Command |
|---|---|
| Rust checks | `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` |
| TypeScript | `pnpm install`, `pnpm lint`, `pnpm -r build`, `pnpm -r test` |
| Manifest | `pnpm -r build`, then `sprout validate .` (Croft `v0.1.1`'s `sprout-cli`) |
| Benchmarks | `pnpm gen:large`, then `cargo bench -p bloom-core` |
| Sync the design docs | `scripts/sync-design-docs.py --src <vault>/projects/bloom` (or set `$BLOOM_DESIGN_DOCS`) |
| Check they're current | `scripts/sync-design-docs.py --check` |

Before reporting a task done, all checks pass; report real output, failures included.

## 6. Code conventions

- Every source file starts with `SPDX-License-Identifier: MPL-2.0` and `Copyright (C) <year> Bloom contributors`.
- Rust: edition 2024, rustfmt defaults, clippy clean, `thiserror` for errors, no `unwrap` outside tests.
- TypeScript: strict, Biome; Lit components named `bloom-<thing>`; views follow Event → Action → State + Effect.
- Dependencies: Apache-2.0, MIT, BSD, ISC, MPL-2.0 only; say why in the PR.
- Comments explain *why*.

## 7. Current state

| | |
|---|---|
| Milestone | **M1 Gallery** — plan in `plans/M1.md` (approved 2026-12-07); M0 done 2026-12-07 |
| Next | M1-11 rest: opener (needs Croft) and Copy Path (needs a decision); #13 and #14 need a real host; video tiles have no first frame or length yet; #9 and #10 still need measurements on an idle machine with a visible window |
| Croft | plugin API v0 is out (tag `v0.1.1`): the sidecar is on `srctool-sprout`; the views get `@srctool/sprout` and the fake host when M1 needs them |
