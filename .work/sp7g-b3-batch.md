# sp7g-b3-batch — Plan 7G Task 3 (`fin batch` over every composable write)

## Goal
Task 3 (batch through `lines.rs`, one tx, `$<kind>N` bindings) plus the keyed-retry design of 2026-11-20 (plan Task 3 note, arch §9.2): look the key up before planning; a committed key is answered from the commit alone; a line echoes only ops provably its own.

## Status
- [x] Task 3 built, reviewed three times (4486b132, 43b7b88d, 4652c9f0, 9121942e).
- [x] Keyed-retry design built in 2e92d4ec (unit tests green); server tests not run yet. Lookup first (`Builder::look_up`, `hashed_input`), replay planning holds every error, look again before a keyed failure, `echo_owner.rs` (exact / derived ownership), echo and `keyframe::echo_key` read owned ops only, nested insert through the shared insert echo.

## Next step
- Finish fin-node `build`/`build:test` (the `copy-workers.mjs` step), run `FIN_REQUIRE_SERVER=1 cargo test -p fin --test cli_batch --test cli_idem_echo --test cli_captions`, fix what fails.
- Red runs: restore builder/echo/keyframe/mod/tests/lines_round_trip_tests from 35c52ea3, drop echo_owner*.rs, run the new tests, restore.
- Then `cargo test -p fin`, clippy; coordinator re-review and merge.

## Blockers/questions
- Stopped: free disk fell under 20 GB on the build host (other runs); resume when there is room.
- `batch_retry_ambiguous_op_is_null`: the brief's case (overwrite insert, then `clip.trim c3`) is not ambiguous (an overwrite insert emits no `item.trim`); the test uses a transition update plus a new one instead, which the old code already nulled (not red before).

## Last verification
- 2e92d4ec: `cargo check -p fin --tests` clean; `cargo test -p fin --bin fin` 222/222; `cargo fmt --all`.
- 9121942e: fmt, clippy, `cargo test -p fin --bin fin` 216/216, `cli_batch` 13/13, `cli_captions` 6/6 (server).
