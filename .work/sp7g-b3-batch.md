# sp7g-b3-batch — Plan 7G Task 3 (`fin batch` over every composable write)

## Goal
Step 0 (Task 2 re-check fixes), then Task 3: batch through `lines.rs`, one tx for the whole input (OD1), derived composable list, `$<kind>N` bindings.

## Status
- [x] Step 0: Task 2 re-check fixes (4486b132)
- [x] Task 3 built and ticked in `TASKS.md`; unit, `cli_batch` (server) and both mutants done
- [ ] `agent-attribution.test.ts` (`argshash_matches_fin_own`) and the full verification set

## Next step
- Pass `agent-attribution.test.ts` against this branch's `fin`, then fmt, clippy, workspace tests, `pnpm test`, gates, test:gates, e2e.

## Blockers/questions
- None.

## Last verification
- `cargo test -p fin --bin fin`: 197 passed; `FIN_REQUIRE_SERVER=1 cargo test -p fin --test cli_batch`: 8 passed.
- `node scripts/check-registry.mjs`: no drift (`registry.json` unchanged).
