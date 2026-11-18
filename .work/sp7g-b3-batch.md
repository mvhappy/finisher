# sp7g-b3-batch — Plan 7G Task 3 (`fin batch` over every composable write)

Goal: Step 0 (Task 2 re-check fixes), then Task 3 (batch through `lines.rs`, one tx, derived list, `$<kind>N` bindings).

## Status
- [x] Step 0: Task 2 re-check fixes (schema.rs comment, attribution.ts dead branch, arity messages, scalar arity, `timeline: null`, hyphen-values min == max, `no_argument_shares_a_global_id`)
- [ ] Task 3: code and tests written in this worktree, uncommitted (not built: disk below 25 GB)

## Decisions
- Keyframe time-form inserts in a batch line bind `$kfN` (key form of the same insert, planned in the same frame); a single command keeps the time form.

## Next step
- Build, run `cli_batch.rs` and the lines tests, then the full verification set.

## Blockers/questions
- Build host disk: 19 GB free and falling (other jobs' target dirs), below the 25 GB floor; stopped and reported to the coordinator.

## Last verification
- `cargo test -p fin --bin fin lines`: 26 passed (Step 0).
- `agent-attribution.test.ts` against the new binary: not yet run (needs the `fin` build).
