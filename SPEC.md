<!-- Template for a task spec. Copy it, fill every section, delete these comments. One spec per issue. -->

# <Title>

| | |
|---|---|
| Issue | srctool/bloom#<number> |
| Milestone | <milestone/m<n>> |
| Croft plugin API | <none, or the tag it needs, for example v0.5.0> |

## Goal
<What is true afterwards that is not true now, in one or two sentences. Name the requirement (FR-xx, NFR-xx, AC-xx) it serves.>

## Scope
**In:**
- <…>

**Out:**
- <What this task does not do, and where it goes instead. Don't build ahead of the milestone's plan.>

## Contract impact
<Does the protocol (`protocol/schema/bloom.json`), a BL decision or the manifest's permissions (`sprout.toml`) change? Each of those needs a stop and a question first (AGENTS.md §1). Croft bumps first: if Bloom needs a new or changed plugin API, it lands in `srctool/croft` and is tagged before Bloom follows. If nothing changes, write "none".>

## Acceptance
- [ ] <A checkable statement, in the user's terms>
- [ ] <Tests named after the requirement they cover (`FR-4 …`)>

## Checks
- [ ] `cargo fmt --all --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace` (tests that need FFmpeg skip locally and always run in CI)
- [ ] `pnpm install --frozen-lockfile`, `pnpm exec biome ci .`, `pnpm -r build`, `pnpm -r test`
- [ ] `cargo deny check licenses bans sources`
- [ ] `sprout validate .`
- [ ] Not runnable here, left to CI or to Wiki: <a real window, a real host, Windows or macOS by hand, FFmpeg-dependent tests>

## Hand-back
`Ready for PM: #<number>, .worktree/<task-id>-<slug>`
