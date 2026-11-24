# d51-t3-typed-errors (errors plan Task 3, #323)

## Goal
Typed `FinError` details by code, writers checked in tests (`finish()`, server strict mode), the ratchet.

## Status
- Steps 3.1-3.4 done and ticked; the plan's Task 3 "As built" note is written.
- 3.3 strict runs (2026-11-24, after merging sp4c-edit-breadth): finisherd 387 files in batches of six, `fin` 57 binaries with FIN_REQUIRE_SERVER=1. No strict refusal outside strict-errors.test.ts's own cases; no row typed by the runs.
- Fixed from the runs: DETAIL_KEYS (os, sessionId, sha256); contracts JOB_ERROR_CODES lists JOB_INPUT_INVALID.
- Failures left are base failures: #560, #615, #644, #698.

## Next step
- Tick step 3.5 once the coordinator accepts the verification below; then the Batch B review (Tasks 3-4) and Task 3b.

## Blockers/questions
- HTTP front error bodies (`http/front.ts` send) are not strict-checked; only the RPC protocol (recorded in the plan).

## Last verification
- 2026-11-24 after merging sp4c-edit-breadth at a06fd4ac6: everything below re-run and green; gates 54 of 55 (check-typecheck: exports-pin `Extra`, base failure #696).
- cargo test -p fin-errors ok; cargo test -p fin --test catalogue_details ok; clippy -p fin-errors -p fin --all-targets --features fin-store/test-hooks -D warnings ok.
- node --test check-error-ledger + generate-errors: 15 passed. contracts test: 170 passed. tsc finisherd, contracts, preview: clean.
