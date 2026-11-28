# sp8c-i29-model-choice (8C Task 29, #848)

## Goal
The model choice: per-model `languages`, `models.choose`, nothing fetched until chosen, analysis
on the chosen subset for the run's language, stages per chosen language, `fin models`, picker.

## Status
- implemented and verified; Task 29 ticked, As-built note written
- awaiting the owner's review and landing (not landed here)

## Blockers/questions
- open (As-built): apps/web wiring of the headless picker; detected language inferred from the lacked model

## Next step
Owner review; on landing, the merge deletes this file.

## Last verification (2026-11-28)
- finisherd tsc: pass; vitest list (analysis-, library/, plugins-, models, agent-jobs-modes, picker): 841 pass
- cargo test -p fin-plugin-api -p fin -p fin-errors (FIN_REQUIRE_SERVER=1): pass
- cargo clippy --workspace --all-targets -D warnings: pass; node scripts/gates.mjs: see final run
