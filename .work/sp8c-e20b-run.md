# sp8c-e20b-run — 8C Task 20b

## Goal
`fin transcript show|cut|keep` start an analysis on a miss (`analysis.run`, then read by ref); `show --no-wait` prints the job; `fin analysis run`; `MODELS_FETCHING` (owner decision 2026-11-27, exit 5).

## Status
Done; merged with home/sp4c-edit-breadth; plan 20b ticked with its as-built note. Awaiting the owner's review and landing.

## Next step
Owner review. Open design point for review: caption import --from-transcript, caption resync and apply's paper edits only read (plan deviation note).

## Blockers/questions
None.

## Last verification (2026-11-27, after the merge)
- pass: `FIN_REQUIRE_SERVER=1 cargo test -p fin --no-fail-fast` (925 tests, 0 failed).
- pass: `cargo clippy --workspace --all-targets -- -D warnings`.
- pass: `node scripts/gates.mjs`, all 58, after the module move.
- After the move (no behaviour change), rerun and passing: fin's bins plus `cli_transcript`, `cli_transcript_run`, `cli_apply_paper` and `cli_output_schema` (436 tests).
- finisherd not touched: tsc and vitest not applicable.
