# sp7g-d9h-rerun-mode

## Goal
`history::merge::rerun_mode` takes the replay mode from the origin root's kind (owner
decision 2026-11-18): a copy of an undo, redo or revert re-runs `Internal` at every hop.

## Status
- Fix landed: copies re-run by origin root kind; 4 new tests failed first (INVALID_OP
  `sides` at the second hop), now pass.

## Next step
- Full fin-core, workspace, gates verification.

## Blockers/questions
- None.

## Last verification
- `cargo test -p fin-core --test merge_rerun_mode`: 4 passed.
