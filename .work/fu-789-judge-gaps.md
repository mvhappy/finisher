# fu-789-judge-gaps

## Goal
Fix #789: the seen-rev judge passes (1) a trim/slide of an item below the record that made or
moved it, (2) an overwrite insert past another author's append.

## Status
- Fix and pinned cases committed (`seen_sweep.rs`, `seen_oracle/cases_789.rs`).
- Rule: a position with a span reads back through an append's shifts (generalises #724's
  `Plan::range`); a trim/slide/merge reads its swept range by position where its item does
  not lie.

## Next step
- Measure shares (measure_shares, seeds 1-200 x 4096); adjust floors only if they move.
- Update D41 / sp4 §4.3 text; `pnpm gates`; push.

## Blockers/questions
- Overlap with #724 (`fu-l2-724-close-range`, 5895164ef): its `Plan::range` and the
  `old.as_ref().filter(|_| !range)` line in `seen_judge::step` meet this branch's per-position
  rule (`filter(|_| len.is_none())`); on re-merge keep this branch's rule, drop `range`
  (a close's `from` has a span, so it is covered).

## Last verification
- cargo test -p fin-core (1708 pass); fin-store seen_rev/tx_seen_rev/seen_history; fin-wasm;
  clippy fin-core+fin-wasm -D warnings: clean.
