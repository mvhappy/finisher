# sp8c-i29-model-choice (8C Task 29, #848)

## Goal
The model choice: per-model `languages`, `models.choose`, nothing fetched until chosen, analysis
on the chosen subset for the run's language, stages per chosen language, `fin models`, picker.

## Status
- implemented; review of ee1aa76d1 (B1 + 8 optional) fixed test first; pins check added
- re-check fixes (N1, N2, O1-O5) in c1b367500; its partialBytes clippy fix after it

## Next step
- review of c1b367500 and the clippy fix; then land submit --task 848

## Blockers/questions
- open (As-built): apps/web wiring of the headless picker; detected language inferred from the lacked model

## Next step
Owner review; on landing, the merge deletes this file.

## Last verification (2026-11-28, after the re-check)
- cargo test -p fin-node -p fin-plugin-api, fin-core events_analysis: 468 pass, 1 fail
  (host_api_features item.relink: integration red, fixed by l3's queued fu-schema14-skew)
- clippy fin-core fin-node fin-plugin-api -D warnings: pass; check-model-pins tests: pass
- vitest analysis-*, contracts model-picker, plugins job-submit: 198 pass
- gates: 58/59 before the size fix (file-size), clippy-config and file-size pass after
