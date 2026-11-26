# l4-12-models-watch-limit

## Goal
#12: per-principal cap on open `models.watch` streams (`MODEL_WATCHES_MAX` = 16, `TOO_MANY_WATCHES {limit}`), same `CallSlots` as `jobs.wait`/`jobs.watch`.

## Status
- Done: CallSlots shared (`apps/finisherd/src/call-slots.ts`); models.watch bounded; spec 8 §8.2 as built.

## Next step
- Coordinator: review, merge into sp4c-edit-breadth, close #12 citing the merge.

## Blockers/questions
- none

## Last verification
- vitest: analysis-models-watch-limit (x4), analysis-models, jobs-rpc-limits, jobs-rpc: 29/29 pass; red without the hold
- tsc apps/finisherd and packages/contracts clean; check-file-size, -strip-types, -error-ledger, -generated-types, -cloud-imports, -commit-messages pass
