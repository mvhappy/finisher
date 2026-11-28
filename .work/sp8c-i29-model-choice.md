# sp8c-i29-model-choice (8C Task 29, #848)

## Goal
The model choice: per-model `languages`, `models.choose`, nothing fetched until chosen, analysis
on the chosen subset for the run's language, stages per chosen language, `fin models`, picker.

## Status
- done: fin-plugin-api `ModelRef.languages`, validation, `field:models[].languages`; `ModelInfo.languages|chosen`; `ANALYSIS_LANGUAGE_NOT_CHOSEN`
- todo: control.db plugins 0009, manager choose/gating, models.choose RPC, selection module
- todo: run/run-library/recipe, analyze prepare + job.submit subset checks, workerError mapping
- todo: stage per chosen subset, console + fin commands, picker (contracts), speech manifest languages
- todo: tick Task 29 + As-built note; full verification list

## Owner decisions (2026-11-28)
- picker: headless view-model in packages/contracts; apps/web wiring is open
- feature id required; older host refuses (plan's "ignores" was wrong)
- models.choose: plugin.admin; add `finisherd models choose`; fixes name picker + console
- detect run: 1 available language forced; ≥2 detect on the union; outside: typed error

## Next step
plugins 0009 migration and the manager tests (analysis-models.test.ts).

## Last verification
cargo test -p fin-plugin-api: pass.
