# sp8c-d17b-run — 8C Task 17, run half

## Goal
`analysis.run`, `analysis.runLibrary`, recipes, analyzer choice, params and the making half of
`analysis.status` (plan 8C Task 17-run), test-first; record and admit every run's input.

## Status
- fin-core `RecipeInput.language` (owner decision 2026-11-27) + fin-node `analysisLanguage`: done, tests pass.
- analyze kind `prepare` language check: in progress.
- choose.ts, params.ts, recipe.ts, run.ts, run-library, status making, contracts, wiring: todo.
- calls-analysis `reached()` honours admitted input for project-wide rights (owner decision): todo.

## Next step
Failing tests in `apps/finisherd/test/analysis-run*.test.ts`, then implement.

## Blockers/questions
- No content-language setting exists (arch §17.1): `contentLanguageOf` seam answers none for now.

## Last verification
- `cargo test -p fin-core --test analysis_language --test analysis`: 42 passed.
