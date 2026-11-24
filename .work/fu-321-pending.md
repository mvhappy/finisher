# fu-321-pending

Goal: fix #585, #586 (1)-(5), #573, #574, #575 in crates/fin-wasm/src/core/pending*.rs; #572 untouched.

## Status
- Done, ready for the coordinator to land: #585, #586 (1) (2) (5), #573, #574, #575 tests.
- Open #586 (3): a non-head tx's own record still drops its dependants (NOT_FOUND).
- Open #586 (4): the head's inverse mirrors its record only when their ops are equal (REMOVED for a later tx naming its entity).
- (3) and (4) share a root: the inverse step removes the resolved tx's entities; keeping them needs a new construction or an engine change in fin-core rebase/ (off-limits here).
- Open #586 (6): fin-core rebase/seen.rs has seen_conflicts, but the store never runs it and Tx carries no seenRev; wiring it client-side would drop what the server commits.
- Open #575 (c): generated TS for Event, Row, SendForm, Proposed needs schemars in fin-wasm (a new dependency edge) and a generator entry (Task 5).

## Next step
- Land; move the open items above to the issues on merge.

## Blockers/questions
- none

## Last verification
- cargo test -p fin-wasm: 77 passed, 0 failed, 3 ignored; clippy -D warnings clean; fmt --check clean.
- PROPTEST_CASES=1000 pending_props: 2 passed.
- build-wasm ok (main 10506615 B, worklet 602995 B); node t0.mjs 6/6; gates: all 53 passed.
