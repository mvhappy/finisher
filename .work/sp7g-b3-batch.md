# sp7g-b3-batch — Plan 7G Task 3 (`fin batch` over every composable write)

## Goal
Step 0 (Task 2 re-check fixes), then Task 3: batch through `lines.rs`, one tx for the whole input (OD1), derived composable list, `$<kind>N` bindings.

## Status
- [x] Step 0: Task 2 re-check fixes (4486b132)
- [ ] Task 3: built; unit tests and all `cli_batch` tests (server included) pass; mutants, registry, attribution test, `TASKS.md` tick, full set pending

## Decisions
- Keyframe time-form inserts in a batch line bind `$kfN` (key form of the same insert, same frame); a single command keeps the time form; not when an earlier line bound that name.

## Next step
- Free disk (coordinator's sp7g-a1 leftovers), build in own target dir, run `cli_batch.rs` + lines tests, fix, mutants, `check-registry.mjs --write`, tick `TASKS.md`, full verification set.

## Blockers/questions
- Disk at 20 GB free again (not target dirs; mine is 4.2 GB): stopped per the 25 GB rule.

## Last verification
- `cargo test -p fin --bin fin lines`: 26 passed (Step 0 only).
- `cargo test -p fin --bin fin`: 197 passed; `FIN_REQUIRE_SERVER=1 cargo test -p fin --test cli_batch`: 8 passed.
