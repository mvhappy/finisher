# sp7g-b3-batch — Plan 7G Task 3 (`fin batch` over every composable write)

## Goal
Task 3 (batch through `lines.rs`, one tx, `$<kind>N` bindings) plus the keyed-retry design of 2026-11-20 (plan Task 3 note, arch §9.2): look the key up before planning; a committed key is answered from the commit alone; a line echoes only ops provably its own.

## Status
- [x] Task 3 built, reviewed three times (4486b132, 43b7b88d, 4652c9f0, 9121942e).
- [ ] Keyed-retry design: lookup first (`Builder::look_up`, `hashed_input`), replay planning holds every error, look again before a keyed failure, `echo_owner.rs` (exact / derived ownership), echo and `keyframe::echo_key` read owned ops only, nested insert through the shared insert echo.

## Next step
- Build, show each new test red on 35c52ea3 and green after; full `cargo test -p fin`, fmt, clippy; then coordinator re-review and merge.

## Blockers/questions
- None yet.

## Last verification
- 9121942e: fmt, clippy, `cargo test -p fin --bin fin` 216/216, `cli_batch` 13/13, `cli_captions` 6/6 (server).
