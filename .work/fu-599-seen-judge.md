# fu-599-seen-judge

Goal: #599 item (2): the pending queue sends `seenRev` (the proposing rev) with `seenGeneration`,
and runs the store's seen-rev judgment so a tx the server would refuse is dropped before it is
sent (D50 plan Task 4, open point 5, review fix (4)).

Status: implemented (core/pending_seen.rs, Session::set_author, wasm setAuthor), tests and the
arch §6.6 note in. Not merged.

Next step: coordinator review and merge into sp4c-edit-breadth.

Blockers/questions:
- The sent tx is not judged (its stale rebase can be MOVED_SINCE_SEEN by remap_conflict, even
  for own-device records): its prediction may show a commit the store refuses.
- A judged drop of a non-head tx uses the in-frame excise; the store's path is reject-like.
- Cost: every record re-judges each queued tx over its window (<= 1024 records, rewound).

Last verification: fin-wasm lib pending 10 passed; pending, pending_rebase, pending_props 67
passed, 1 ignored (gates Task 6), also at PROPTEST_CASES=256; judges_as_the_store 4x1024
cases; clippy native (test-hooks) and wasm32 (main); gates 54 of 55 (exports-pin typecheck, #696).
