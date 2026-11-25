# fu-746-judged-own-frame

Goal: #746 — an own record the judge never checked (undo, redo, copy) no longer gives ours
own-frame treatment over another author's unseen change (#703 P1-P3).

Design (step 1, no schema change):
- "Judged" is derivable: a record was judged iff its stored `tx.seenRev` is present. The
  store judges every commit that carries it (`commit.rs`, `SeenRead::judge`); undo/redo build
  theirs without it (`history/undo.rs`) and copies drop it (`history::copied_intent`).
- Rule (narrowed after the design judge's review): a record of ours' author keeps own-frame
  treatment when it was judged, or when it is no copy (merge, cherry-pick) and no compared
  record lies below it in the window. Any other own record is compared as another author's
  (positions read back through its shifts only, #714), in `Judge::step` and `failed_op`;
  `seenThrough` stops below the first compared record (store and fin-wasm alike).
- Cost (safe side): an own undo/copy above an unseen record of another author that changed
  what ours reads refuses ours, naming her own record; one re-read clears it.
- Harness: `Log` stamps `seenRev` on judged records (not on `u*` undos or internal applies),
  and the oracle's `unjudged` reads it.

Status: review follow-up built (copies, cursor stop, append assert, own-record fix text).
Next step: coordinator lands it; then close #746 and drop this file.
Blockers/questions: none.
Last verification: fin-core all tests (test-hooks), fin-store seen_rev + tx_seen_rev,
  fin-wasm pending, clippy -D warnings, fmt, gates; sweep seeds 1-200 x 4096, all four
  runners, 0 failures, shares unchanged from the first cut (put-back checked 146.3 per mille).
