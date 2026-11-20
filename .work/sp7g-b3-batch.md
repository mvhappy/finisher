# sp7g-b3-batch — Plan 7G Task 3 (`fin batch` over every composable write)

## Goal
Step 0 (Task 2 re-check fixes), then Task 3: batch through `lines.rs`, one tx for the whole input (OD1), derived composable list, `$<kind>N` bindings.

## Status
- [x] Step 0: Task 2 re-check fixes (4486b132)
- [x] Task 3 built and ticked in `TASKS.md`; unit, `cli_batch` (server) and both mutants done
- [x] Review blockers 1-5 each confirmed by a failing test, then fixed: 43b7b88d (effect placeholder in param/keyframe paths; keyframe key per line; retry splits per line), 4652c9f0 (first held/unplanned failure wins; commit-time `opIndex` errors gain `details.line`, offset by font pins)
- Side effect of fix 1: `keyframe.remove --key $kfN` (bound earlier in the batch) echoes the key's working id, not the placeholder, as `keyframe.set` already did; a commit's echo still replaces it with the committed id.
- [x] Re-review blockers (#5 blank-line retry, #2 later USAGE, #4 null keyframe line on retry) each confirmed by a failing test, fixed in 9121942e: replay matches insert/split/track.add steps by the committed op's own line suffix; a later USAGE returns the first held failure (keeping its `line`); an unplanned keyframe line echoes the committed op and key.

## Next step
- Coordinator: re-review 9121942e and merge; open items to Gitea issues at merge.

## Blockers/questions
- None.

## Last verification
- 9121942e: `cargo fmt --all --check` ok; `cargo clippy -p fin --all-targets -D warnings` ok; `cargo test -p fin --bin fin` 216/216.
- 9121942e: `FIN_REQUIRE_SERVER=1 cargo test -p fin --test cli_batch --test cli_captions` 13/13 and 6/6; each new or extended test failed on the code before its fix.
- d4e67165 (before the fixes): full workspace set, `pnpm test`, gates, e2e and sandbox suite green (see that commit's handoff); not re-run for the fixes, which stay in `crates/fin` batch/echo code.
