# fu-789-judge-gaps

## Goal
Fix #789: the seen-rev judge passes (1) a trim/slide of an item below the record that made or
moved it, (2) an overwrite insert past another author's append.

## Status
- Fix, pinned cases and sp4 §4.3 note committed; review fixes applied (perf, mask dropped,
  `$`-track skip pinned, spec wording). sp4c-edit-breadth merged in at b2f4c7f5b. #789 open.

## Next step
- Re-review; then merge into sp4c-edit-breadth.

## Blockers/questions
- Overlap with #724 (`fu-l2-724-close-range`, 5895164ef): its `Plan::range` and the
  `old.as_ref().filter(|_| !range)` line in `seen_judge::step` meet this branch's per-position
  rule (`filter(|_| len.is_none())`, `back_as(.., from)`); on re-merge keep this branch's
  rule and drop `range` (a close's `from` has a span, so it is covered). Its `seen_judge` doc
  sentence on `Plan::range` and the `range` field doc in `seen_reads` go too, and so does
  `use crate::ops::Op;` in `seen_judge.rs` (else clippy fails on an unused import).
- On that re-merge, `seen_reads::at` is now `at_on` (one pass); `seen_pos::exempt` is now
  `Appends::exempt`, built once per step.

## Last verification
- cargo test -p fin-core (1715 pass); fin-store seen_rev/tx_seen_rev/seen_history (41);
  fin-wasm (145); clippy fin-core+fin-wasm --all-targets -D warnings; fmt --check; pnpm gates.
- measure_shares seeds 1-100 x 4096: per-seed tallies identical before/after the perf change
  and the mask removal (400/400 runs; all seeds pass).
- seen_rev_bench, 40 trims: 1024 rec 957 -> 373 ms, 4096 rec 3.75 -> 1.40 s (base 363 ms, 1.36 s).
