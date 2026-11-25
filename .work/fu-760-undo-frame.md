# fu-760-undo-frame

## Goal
#760: the e2e history scenario's step 14 write (seen-rev judged) passes: her own copy
(judge ruling 2026-11-25) moves her frame like her undo; oracle proof.

## Status
- Built, tested, specs updated; ready to push and merge into sp4c-edit-breadth.

## Next step
- Coordinator: push to Gitea, merge.

## Blockers/questions
- Sweep placement seed 96 (seeds 1-300 x 4096) fails on a history of bob's records only
  (a linked move over his appends): pre-existing, independent of #760; needs an issue.

## Last verification
- e2e history PASS; gates 57/57; fin-core test-hooks, fin-store seen_rev/tx_seen_rev/
  recover/seen_history/merge/pick/lib, fin-wasm pending, fin cli_seen_write: green.
