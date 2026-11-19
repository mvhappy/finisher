# sp7g-d9h-rerun-mode

## Goal
`history::merge::rerun_mode` takes the replay mode from the origin root's kind (owner
decision 2026-11-18): a copy of an undo, redo or revert re-runs `Internal` at every hop.

## Status
- Done, review follow-ups applied: merge→pick and pick→pick tests (each fails with
  `pick.rs` reverted to `rerun_mode(r, None)`), redo test isolated, first-hop premises
  pinned, `Roots::root_kind` replaces the second root read, spec §merge re-run line.
- Ready for the coordinator to merge.

## Next step
- Coordinator review and merge.

## Blockers/questions
- None.

## Last verification
- fmt, clippy `-p fin-core --all-targets -D warnings`: clean.
- `cargo test -p fin-core`: 1049 passed.
- `FIN_REQUIRE_SERVER=1 cargo test --workspace --no-fail-fast`: 4990 passed, 5 ignored;
  190 `fin` server tests not run (no `apps/finisherd/node_modules` in this checkout).
