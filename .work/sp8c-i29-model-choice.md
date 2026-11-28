# sp8c-i29-model-choice (8C Task 29, #848)

## Goal
The model choice: per-model `languages`, `models.choose`, nothing fetched until chosen, analysis
on the chosen subset for the run's language, stages per chosen language, `fin models`, picker.

## Status
- done: fin-plugin-api `ModelRef.languages`, validation, `field:models[].languages`; `ModelInfo.languages|chosen`; `ANALYSIS_LANGUAGE_NOT_CHOSEN`
- written (untested yet): plugins 0009, manager choice, models.choose, model-choice.ts, run/run-library,
  prepare + job.submit subset, KindSpec.workerError, stages, console choose, picker, speech languages
- written: plan tick + As-built note (re-check against test results)
- todo: run vitest list, cargo tests, clippy, gates; fix fallout

## Owner decisions (2026-11-28)
- picker: headless view-model in packages/contracts; apps/web wiring is open
- feature id required; older host refuses (plan's "ignores" was wrong)
- models.choose: plugin.admin; add `finisherd models choose`; fixes name picker + console
- detect run: 1 available language forced; ≥2 detect on the union; outside: typed error

## Next step
run the vitest list (binaries building), then cargo/clippy/gates.

## Last verification
cargo test -p fin-plugin-api: pass.
