# sp7g-d9h-rerun-mode

## Goal
`history::merge::rerun_mode` takes the replay mode from the origin root's kind (owner
decision 2026-11-18): a copy of an undo, redo or revert re-runs `Internal` at every hop.

## Status
- Done; ready for the coordinator to merge.

## Next step
- Coordinator review and merge.

## Blockers/questions
- None.

## Last verification
- fmt, clippy `-D warnings`: clean. `cargo test -p fin-core`: 1047 passed.
- `FIN_REQUIRE_SERVER=1 cargo test --workspace --no-fail-fast`: 5178 passed, 5 ignored.
- `node scripts/gates.mjs`: 40 passed. `pnpm test:gates`, `pnpm sandbox:suite`: ok.
