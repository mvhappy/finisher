# fu-599-seen-judge

Goal: #599 item (2): the pending queue sends `seenRev` (the proposing rev) with `seenGeneration`,
and runs the store's seen-rev judgment so a tx the server would refuse is dropped before it is
sent (D50 plan Task 4, open point 5, review fix (4)).

Status: implemented with the review fixes (nothing judged while a sent tx is in flight; head
drop path pinned; SEEN_TOO_OLD checked first and without other authors' records; no per-tx
clones; details.seen head/baseRev as the store reports). Not merged.

Next step: coordinator re-review and merge into sp4c-edit-breadth.

Blockers/questions:
- The sent tx is not judged (its stale rebase can be MOVED_SINCE_SEEN by remap_conflict, even
  for own-device records): its prediction may show a commit the store refuses.
- details.seen head/baseRev assume the txs before it commit at the next revs (a foreign record
  in between makes the store's head higher).
- judges_as_the_store catches the old in-flight behaviour only at a few thousand cases; the
  deterministic test is in_flight_sent_premise_drops_nothing.

Last verification: fin-wasm lib pending 10 passed; pending 30 passed, 1 ignored; pending_props
4 passed (also PROPTEST_CASES=512; judges_as_the_store at 4096); pending_rebase 38 passed;
clippy native (test-hooks) and wasm32 clean; gates 54 of 55 (exports-pin typecheck, #696).
