# sp6d-g: 6D Tasks 25-26 (e2e `layers` scenario, Linux validation), issue #125

## Goal
Plan `docs/superpowers/plans/2026-11-14-sub-project-6d-layers.md` Batch G: Task 25 (layers scenario,
goldens, CI) and Task 26 (Linux validation, spec §28). Task 27 (6D as built) is next, not on this branch yet.

## Status
- Tasks 25 and 26 done and ticked; Task 25 review fixes S1, S2 and the optional gate/copy fixes in.
- Residuals filed: Gitea 268-274 (label 6D); macOS/Windows rows commented on 235 and 234.

## Next step
- Coordinator lands the branch; Task 27 folds spec §28 into "Sub-batch 6D as built".

## Blockers/questions
- none

## Last verification
- fin-workers --features test-hooks 469/0; clippy fin-workers, fin-compositor, fin-captions; gates 41; pnpm e2e 21 scenarios; gate tests 15.
