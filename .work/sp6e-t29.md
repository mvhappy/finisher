# sp6e-t29: 6E Task 29, notices, fin status, undo and the caches (#827, lane l3)

## Goal
Plan 6E Task 29 (docs/superpowers/plans/2026-11-14-sub-project-6e-export.md): refresh notices, `fin status` refreshed list, undo of a refresh declines its fingerprint, old caches (media and analysis) pinned until the undo horizon, new caches queued, journal holds no path; a person's `fin asset refresh <asset> --undo` (owner, 2026-11-28); Batch I as-built notes in spec 6 §31 and arch §6.7.

## Status
- Built and committed: `--undo` end to end; second review's findings fixed (forged revert txId refused at the commit gate, undo/redo chains of a revert in the search and the aftermath, asset read at the refresh's parent rev via `snapshotAt`, `expect` required and bound to the refresh); spec 6 §31 residuals recorded.

## Next step
Re-review; merge integration; land with Task: #827; tasks done 827.

## Blockers/questions
- None.

## Last verification
2026-11-28: cargo test -p fin-node 366 passed/1 ignored; fin cli_asset_refresh 19, cli_asset_refresh_undo 4, cli_output_schema 12; clippy fin+fin-node --all-targets -D warnings clean; fin-node build:test; vitest (media-refresh*, vetted, protected, protocol, contracts output-conventions/scopes, template-check, fin-node engine) 302 passed; finisherd typecheck clean; gates 59/59.
