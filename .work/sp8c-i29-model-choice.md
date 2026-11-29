# sp8c-i29-model-choice (8C Task 29, #848)

## Goal
The model choice: per-model `languages`, `models.choose`, nothing fetched until chosen, analysis
on the chosen subset for the run's language, stages per chosen language, `fin models`, picker.

## Status
- implemented; review of ee1aa76d1 (B1 + 8 optional) fixed test first; pins check added
- re-check fixes (N1, N2, O1-O5) in c1b367500; its partialBytes clippy fix after it
- re-check review (Opus 5.5): no blockers; points 2-4 fixed, 1 dropped (see the commit)

## Next step
- land submit --task 848; land wait

## Blockers/questions
- open (As-built): apps/web wiring of the headless picker; detected language inferred from the lacked model

## Last verification (2026-11-28, after the re-check review; fresh lane target dir)
- cargo test -p fin-node -p fin-plugin-api, fin-core events_analysis: 468 pass, 1 fail
  (host_api_features item.relink: integration red, fixed by l3's queued fu-schema14-skew)
- clippy fin-core fin-node fin-plugin-api -D warnings: pass; finisherd tsc: pass
- vitest analysis-*, plugins-calls-analysis, contracts model-picker, plugins job-submit: 234 pass
- gates: all 59 pass
- After merging integration: output-conventions OUTPUT_UNION_TAG on models.watch fixed by a wire tag
  (event: state|choice, 52206dad7): contracts 241 pass, finisherd analysis 44, tsc clean, gates 60.
