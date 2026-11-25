# fu-729-oracle-undo-slide

## Goal
#729: the seen-rev oracle's `mixed()` commits undos (and redos) as internal applies, so random
histories reach undos of slides; count the old substitution, fail on an undo that cannot be
committed, re-run soundness, re-measure the floors.

## Status
- Undos internal, counted (`seen_oracle::Undos`); panic when an inverse fails right after its
  record; stale undos (other author since) dropped, counted, bounded by `STALE_MAX`.
- `measure_shares` (ignored) sweeps seeds; floors re-measured (seeds 1-200 x 4096, 1-400 x 512).
- `the_oracle_checks_undos_of_slides`: fixed seed, 512 cases, at least one checked.
- Sweep 1-200 x 4096, all four runners: 0 failures; no judge gap found.

## Next step
- Owner review; merge into sp4c-edit-breadth.

## Blockers/questions
- Stale undos are dropped, not rebased as `history::undo` plans them (follow-up if wanted).

## Last verification
- 2026-11-25: cargo test -p fin-core 1603 passed (2 ignored); clippy -D warnings clean; gates 56/56; sweeps 1-200 x 4096 and 1-400 x 512, four runners, 0 failures.
