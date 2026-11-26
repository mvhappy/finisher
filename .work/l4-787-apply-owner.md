# l4-787-apply-owner

## Goal
#787: a keyed `fin apply` retry answered from the log owns placeholder groups by edit index
(0-based), not batch's 1-based lines; batch unchanged.

## Status
- `echo_owner::Suffix {Line, Index}` read from the step echo (`index` vs `line`); `align`
  fits an apply group to step `i` exactly, a batch line `l` to steps `< l` as before.
- Tests: `echo_owner_tests::apply_suffixes_are_edit_indexes`,
  `cli_apply::keyed_retry_from_the_log_echoes_each_edits_placeholders`.

## Next step
- Gates, then merge into sp4c-edit-breadth.

## Blockers/questions
- None.

## Last verification
- 2026-11-26 (review fixes): `cargo test -p fin --test cli_apply --test cli_batch --test cli_idem_echo`
  (FIN_REQUIRE_SERVER=1) 11/22/12 ok; `--bin fin -- echo_owner echo commands::tests::
  builder apply batch` 58 ok, `echo_owner committed_echo` 9 ok; `cargo clippy -p fin --all-targets -D warnings` clean.
