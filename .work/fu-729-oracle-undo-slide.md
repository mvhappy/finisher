# fu-729-oracle-undo-slide

## Goal
#729: the seen-rev oracle's `mixed()` commits undos (and redos) as internal applies, so random
histories reach undos of slides; count the old substitution, fail on an undo that cannot be
committed, re-run soundness, re-measure the floors.

## Status
- Undos internal, counted (`seen_oracle::Undos`); panic when an inverse fails right after its
  record; stale undos (other author since) dropped, counted, bounded by `STALE_MAX`.
- `measure_shares` (ignored) sweeps seeds; floors re-measured (seeds 1-200 x 4096, 1-400 x 512).
- `the_oracle_checks_undos_of_slides`: fixed seed, 2048 cases, at least one checked.
- Sweep 1-200 x 4096, all four runners: 0 failures; no judge gap found.

## Next step
- Owner review; merge into sp4c-edit-breadth.

## Blockers/questions
- #745: stale undos are dropped, and undos over the other author's records committed raw,
  not rebased as `history::undo` plans them (`Undos::stale`, `Undos::over`).

## Last verification
- 2026-11-25 (review fixes): cargo test -p fin-core 1603 passed (2 ignored); clippy clean; gates 56/56; measure_shares 1-20 x 4096, four runners, 0 failures.
