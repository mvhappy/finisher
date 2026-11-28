# sp8c-i29-model-choice (8C Task 29, #848)

## Goal
The model choice: per-model `languages`, `models.choose`, nothing fetched until chosen, analysis
on the chosen subset for the run's language, stages per chosen language, `fin models`, picker.

## Status
- implemented; review of ee1aa76d1 (B1 + 8 optional) fixed test first; pins check added
- merged home/sp4c-edit-breadth; Task 22's speech e2e passes with the choice
- awaiting the owner's review and landing (not landed here)

## Blockers/questions
- open (As-built): apps/web wiring of the headless picker; detected language inferred from the lacked model

## Next step
Owner review; on landing, the merge deletes this file.

## Last verification (2026-11-28)
- finisherd tsc: pass; vitest list: 855 pass, 3 skipped
- cargo test -p fin-plugin-api -p fin-errors: pass; FIN_REQUIRE_SERVER=1 cargo test -p fin: pass
- clippy --workspace --all-targets -D warnings: pass; gates: all 59 pass
- speech e2e (FIN_REQUIRE_MODELS=1, verified store): ok in 33.3 s
