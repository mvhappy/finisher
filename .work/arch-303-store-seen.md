# arch-303-store-seen

## Goal
Seen-rev plan Task 3 (#303, arch D41): `Store::commit` refuses a write whose footprint changed
since `seenRev`; the cursor's generation is checked under the write lock.

## Status
- Store wiring done (`branch/seen_window.rs`, `commit.rs::plan`), tests in
  `crates/fin-store/tests/seen_rev.rs` (plan 3.0 + 3.1 cases, #634 item 6).
- `seenGeneration` parsed from the commit meta (`fin-node/src/journal/ctx.rs`).

## Next step
- Spec step 3.4 (sub-project 4 §4.3, as built): held back, `arch-309-specs` and
  `fu-623-bind-once` edit the same spec file; add it once they land.
- Batch 1 review (Codex) of Tasks 1–3.

## Blockers/questions
- None in code. Server switch-on (#634) is a separate branch.

## Last verification
- 2026-11-24: fin-store 1106 tests, 1 env-only failure (scan non_utf8 on /dev/shm);
  fin-node 319 ok; fin-core seen_rev 34 ok; clippy fin-store/fin-node/fin-core clean.
- gates 5/54 fail: 4 need node_modules (absent in this worktree), 1 is fin-workers tests
  not compiling on sp4c-edit-breadth itself (untouched here).
