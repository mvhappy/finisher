# fu-l2-724-close-range

Goal: #724 — `track.closeRange` (+ internal `track.openRange`), schema 10 → 11 (breaking), rebase
and seen-rev rules per lane C, and `paper_edit` closing ranges instead of the stand-in clip.

Status:
- Done: ops + inverse, dispatch/lists, anchors, strict re-run rule (`rerun::range_conflict`),
  per-position seen spans, schema 11 step files + v10 goldens, fin-store m0013 (DB 13), feature
  row, SDK entry, registry gate (COMMAND_LATER), gen4c/keyed generators, exact oracle check,
  paper_cut rewrite, tests (ops/rebase/seen/paper/props), version-keyed test rebasing.
- Open: spec §3.2/§4.3 lines, 8C plan Task 19 notes, #728 Task 20 rows (lane C notes).

Next step: docs; full verification (fin-core, fin-store, fin, fin-node, fin-wasm, plugin-api,
clippy, fmt, tsc, gates); send to lane C for review.

Blockers/questions: none. [O] choices recorded in the PR/report.

Last verification: targeted fin-core suites pass (ops_close_range, rebase_close_range,
seen_rev_close_range, paper_edit, props_*); full runs pending.
