# sp8c-d18-stages

## Goal
8C Task 18: a library stage per analyzer and the `transcripts` catalog extension (plan 8C, Task 18, Decision 21).

## Status
- Done: `analysis/{stage,catalog-ext}.ts`, the 5D additions (`StageSpec.job`, `unregisterStage`, three `FREE_CODES`), `PluginTables.onChange`, `ModelsTag` (one model manager per server), wiring in `main.ts`, tests, plan tick and As-built note (owner decision recorded: interim fetch rule, replaced by Task 29).

## Next step
- Fix `analyzeCombine` (`jobs/kinds/analyze.ts`): the cold kind runs `combine` on the plugin's raw answer before `onOutput`, so the added `items`/`itemErrors` fail `analyzeResultCheck` (`PLUGIN_OUTPUT_INVALID`). Add 5D's batch shape after the commit (wrap `onOutput`'s outcome), not in `combine`. Then rerun `analysis-stage`, merge `home/sp4c-edit-breadth` (plan conflict: keep both sides), and run the remaining checks and gates.

## Blockers/questions
- None.

## Last verification
- finisherd `tsc`: pass. `analysis-catalog.test.ts`: 4/4 pass. `analysis-stage.test.ts`: red run against the pre-change 5D code, 17/17 fail; current code, the pure version check passes, the pump tests fail on the `analyzeCombine` bug above. clippy, gates and the full vitest set not run.
