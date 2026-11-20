# sp7g-b3-batch — Plan 7G Task 3 (`fin batch` over every composable write)

## Goal
Task 3 (batch through `lines.rs`, one tx, `$<kind>N` bindings) plus the keyed-retry design of 2026-11-20 (plan Task 3 note, arch §9.2): look the key up before planning; a committed key is answered from the commit alone; a line echoes only ops provably its own.

## Status
- [x] Task 3 built, reviewed three times (4486b132, 43b7b88d, 4652c9f0, 9121942e).
- [x] Keyed-retry design (2e92d4ec, b19b817c and the clippy/size follow-up): lookup first, replay planning holds every error, look again before a keyed failure, `echo_owner.rs` ownership, echo and `keyframe::echo_key` read owned ops only, nested insert through the shared insert echo.

## Next step
- Coordinator: re-review the keyed-retry design commits and merge; open items to Gitea issues at merge.

## Blockers/questions
- `batch_retry_ambiguous_op_is_null`: the brief's case (overwrite insert, then `clip.trim c3`) is not ambiguous (an overwrite insert emits no `item.trim`); the test uses a transition update plus a new one, which the old code already nulled (green before too).
- `keyed_plan_error_looks_again` is a unit test (scripted `tx.get`): the commit gate cannot pause a retry between its lookup and its plan error.

## Last verification
- After the integration merge 5f0bec35: `FIN_REQUIRE_SERVER=1 cargo test -p fin --no-fail-fast` 593 passed, 0 failed; `cargo test -p fin --bin fin` 232/232; `cli_batch` 20, `cli_idem_echo` 11, `cli_captions` 6; `cargo fmt --all --check`, `cargo clippy -p fin --all-targets -D warnings`, `check-file-size.mjs` ok.
- Red on the code before the design (old echo/keyframe/builder/mod with integration's `another_authors`): `keyed_plan_error_looks_again`, `batch_retry_{nested_insert_owns_its_splits, insert_whose_anchor_was_deleted, answers_commit_despite_usage, two_transition_sets, two_caption_imports, changed_line_is_reused_before_planning}`, `keyed_single_retry_answers_commit_despite_usage` failed; `batch_retry_ambiguous_op_is_null` passed (see above).
