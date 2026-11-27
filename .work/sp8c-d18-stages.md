# sp8c-d18-stages

## Goal
8C Task 18: a library stage per analyzer and the `transcripts` catalog extension (plan 8C, Task 18, Decision 21).

## Status
- Done and ticked: stages, catalog extension, 5D additions, `PluginTables.onChange`, `ModelsTag`, `analyzeOutcome` fix; merged `home/sp4c-edit-breadth`.
- Review fixes in progress: B1 (`StageSpec.default`, `runsStage`), B2 (`StageSpec.inputsGone`), optional 1-7; tests written, code in place.

## Next step
- Run the new tests against the old code (fail first), then the full verification set; commit, push.
- Then owner review and landing (lane p3b).

## Blockers/questions
- None.

## Last verification
- tsc pass (fixes in place); vitest not yet run on the fixes.
