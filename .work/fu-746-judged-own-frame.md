# fu-746-judged-own-frame

Goal: #746 — an own record the judge never checked (undo, redo, copy) no longer gives ours
own-frame treatment over another author's unseen change (#703 P1-P3).

Design (step 1, no schema change):
- "Judged" is derivable: a record was judged iff its stored `tx.seenRev` is present. The
  store judges every commit that carries it (`commit.rs`, `SeenRead::judge`); undo/redo build
  theirs without it (`history/undo.rs`) and copies drop it (`history::copied_intent`).
- Rule: a record of ours' author keeps own-frame treatment when it was judged, or when no
  record of another author lies below it in the window (then it met nothing she had not
  seen: the edit-undo-edit run of one author stays free). Any other own record is compared
  as another author's (reads before/after it; positions read back through its shifts only,
  never as an append, #714), in
  `Judge::step` and `Judge::failed_op` alike.
- Cost (safe side): an own undo/copy above an unseen record of another author that changed
  what ours reads refuses ours, naming her own record; one re-read clears it.
- Harness: `Log` stamps `seenRev` on judged records (not on `u*` undos or internal applies),
  and the oracle's `unjudged` reads it.

Status: built and verified; awaiting the coordinator's review and landing.
Next step: review; on landing, close #746 and drop this file.
Blockers/questions: owner may want option (b), judging an unjudged own record lazily (refuse
  ours only if it met his change), to cut the put-back over-refusals; not built.
Last verification: fin-core all tests (test-hooks), fin-store seen_rev + tx_seen_rev,
  fin-wasm pending, clippy -D warnings, fmt, gates 56/56; sweep seeds 1-200 x 4096, all four
  runners, 0 failures; floors re-measured (put-back checked 228.4 -> 146.3 per mille).
