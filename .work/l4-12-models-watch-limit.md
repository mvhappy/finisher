# l4-12-models-watch-limit

## Goal
#12: per-principal cap on open `models.watch` streams (`MODEL_WATCHES_MAX` = 16, `TOO_MANY_WATCHES {limit}`), same `CallSlots` as `jobs.wait`/`jobs.watch`.

## Status
- Implementation and tests written (`apps/finisherd/test/analysis-models-watch-limit.test.ts`).

## Next step
- Coordinator: review, merge into sp4c-edit-breadth, close #12 citing the merge.

## Blockers/questions
- none

## Last verification
- see the latest commit message
