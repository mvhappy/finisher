# sp8c-e20b-run — 8C Task 20b

## Goal
`fin transcript show|cut|keep` start an analysis on a miss (`analysis.run`, then read by ref); `show --no-wait` prints the job; `fin analysis run`; `MODELS_FETCHING` (owner decision 2026-11-27, exit 5).

## Status
Implemented and committed; plan 20b box ticked, as-built note written. Three fin tests still fail (below).

## Next step
- Fix `cli_apply_paper` `paper_without_transcript_sends_reads_only` and `paper_without_transcript_fix_names_fin_transcript`: they likely still expect the old 20a fix text (`NO_ANALYZER_FIX`, now `NOT_ANALYZED_FIX`); read their failure output before changing anything.
- Fix `cli_output_schema` `every_typed_output_is_exercised`: a new declared output is never printed by a test (probably `analysis.run`'s `RunState::Ready` branch or `analysis status`'s typed `making` rows); exercise it.
- Then rerun `FIN_REQUIRE_SERVER=1 cargo test -p fin`, clippy, `node scripts/gates.mjs`.
- Uncommitted-review item: confirm the owner is fine with caption import / resync / apply staying read-only (plan deviation note).

## Blockers/questions
None.

## Last verification (2026-11-27)
- pass: `cargo test -p fin-errors`; `cargo clippy --workspace --all-targets -- -D warnings`.
- fail: `FIN_REQUIRE_SERVER=1 cargo test -p fin --no-fail-fast` (3 tests, listed above); every other target passed, including `cli_transcript` and `cli_transcript_run`.
- not run (shutdown): `node scripts/gates.mjs`. finisherd was not touched, so tsc/vitest don't apply.
- fail-first seen: all 6 `cli_transcript_run` tests and the 2 changed `cli_transcript` tests failed against the base code.
