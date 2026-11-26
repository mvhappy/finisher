# fu-789-judge-gaps

## Goal
Fix #789: the seen-rev judge passes (1) a trim/slide of an item below the record that made or
moved it, (2) an overwrite insert past another author's append.

## Status
- Fix, pinned cases and sp4 §4.3 note committed; ready for review. Not merged, #789 open.

## Next step
- Review; then merge into sp4c-edit-breadth (integration has moved past e6b871d8b: #783).

## Blockers/questions
- Overlap with #724 (`fu-l2-724-close-range`, 5895164ef): its `Plan::range` and the
  `old.as_ref().filter(|_| !range)` line in `seen_judge::step` meet this branch's per-position
  rule (`filter(|_| len.is_none())`, `back_as(.., from)`); on re-merge keep this branch's
  rule and drop `range` (a close's `from` has a span, so it is covered). Its `seen_judge` doc
  sentence on `Plan::range` and the `range` field doc in `seen_reads` go too.

## Last verification
- cargo test -p fin-core (1708 pass); fin-store seen_rev/tx_seen_rev/seen_history (41);
  fin-wasm (144); clippy fin-core+fin-wasm -D warnings; fmt --check; pnpm gates (57).
- measure_shares seeds 1-200 x 4096, base e6b871d8b vs fix: 800/800 pass each; means equal
  within 0.1‰ (placement refused 293.5 -> 293.6). Floors unchanged.
