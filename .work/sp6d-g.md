# sp6d-g: 6D Task 25 (e2e `layers` scenario, reel goldens, CI), issue #125

## Goal
Plan `docs/superpowers/plans/2026-11-14-sub-project-6d-layers.md` Batch G Task 25: `scripts/e2e/layers.mjs`
(+ `layers-lib.mjs`, `layers-golden/{plans,t0}.json`), `no_layer_unavailable_in_corpus`, CI.

## Status
- Branch from integration `2e6883ca` (Batch F).
- Design: the oracle for picture kinds the `reference_render` example cannot decode is the worker's own
  `fin-workers media --replay <dir> --reference` (CPU reference over the worker's picture modules);
  `reference_render --compare` gives T0 hashes and T1 of PNG pairs.
- No fin command inserts an adjustment layer: the scenario commits that one `item.insert` by `tx.commit`.

## Next step
- Failing tests: `no_layer_unavailable_in_corpus`, `replay_reference_is_the_cpu_reference`, the scenario without goldens.

## Blockers/questions
- none

## Last verification
- none yet
