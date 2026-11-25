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
  as another author's (reads before/after it, read back through it as any record's), in
  `Judge::step` and `Judge::failed_op` alike.
- Cost (safe side): an own undo/copy above an unseen record of another author that changed
  what ours reads refuses ours, naming her own record; one re-read clears it.
- Harness: `Log` stamps `seenRev` on judged records (not on `u*` undos or internal applies),
  and the oracle's `unjudged` reads it.

Status: design written; tests and fix next.
Next step: pin P1-P3 (cases_746.rs), split seen_judge.rs, fix, sweep.
Blockers/questions: none.
Last verification: none yet.
