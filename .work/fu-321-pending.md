# fu-321-pending

Goal: fix #585, #586 (1)-(5), #573, #574, #575 in crates/fin-wasm/src/core/pending*.rs; #572 untouched.

## Status
- #585 done: head drawn from the exact prediction when the concat's head part differs (pending_exact.rs); no rebased events on hold; predicts property compares the drawn queue with the store.
- #586 (1)-(5): open.
- #586 (6): check fin-core rebase/seen.rs for a callable judgment.
- #573, #574, #575: open.

## Next step
- #586 (1)-(5), test-first, in tests/pending_rebase.rs.

## Blockers/questions
- none

## Last verification
- cargo test -p fin-wasm --test pending --test pending_rebase --test pending_props: green (PROPTEST_CASES=600).
