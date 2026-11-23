# arch-325-output-schemas

Goal: D54 Task 3 (#325): declared output schemas, checked in every CLI test, exported and drift-gated, with the untyped ratchet (`docs/superpowers/plans/2026-11-23-arch-fin-commands.md`). Stacked on `arch-325-command-ids` (Task 1, under review).

## Status
- Done: `registry_output` (Output, output_of, lines_of, check, export, fixtures); `output::begin` and the checked `ok`/`stream_line`; `fin schema <cmd> --output`, `fin schema --outputs`; `fin-outputs.json`; `untyped-outputs.txt` (162 ids); `status`, `context`, `budget` typed; gate (drift, `UNTYPED_OUTPUT_ADDED`); spec and plan text.
- Not built (owner pending): the output history differ (`OUTPUT_SCHEMA_BREAKING`, `OUTPUT_SCHEMA_UNCLASSIFIED`, `fin-output-breaks.json`); goes into #541 if Q12 covers it.

## Next step
- Full `cargo test -p fin` with the server, clippy, `node scripts/gates.mjs`; then coordinator review. Merge Task 1 review fixes in when told.

## Blockers/questions
- Owner: does Q12 also defer the output history differ to #541?

## Last verification
- (pending)
