# sp6d-g: 6D Task 25 (e2e `layers` scenario, reel goldens, CI), issue #125

## Goal
Plan `docs/superpowers/plans/2026-11-14-sub-project-6d-layers.md` Batch G Task 25: `scripts/e2e/layers.mjs`
(+ `layers-lib.mjs`, `layers-golden/{plans,t0}.json`), `no_layer_unavailable_in_corpus`, CI.

## Status
- Scenario, goldens (linux-x86_64), corpus test, `--replay --reference` oracle, CI edits committed.
- No fin command inserts an adjustment layer: the scenario commits that `item.insert` by `tx.commit`.

## Next step
- Full set on the final commit; reel goldens re-blessed only if `pnpm e2e` shows they moved.

## Blockers/questions
- none

## Last verification
- `node scripts/e2e.mjs --skip-build layers` PASS twice (T1 worst 58.2 dB, max 3; T0 equal).
- `cargo test -p fin-compositor --test corpus_layers` 2/2; fin-workers replay tests 3/3.
