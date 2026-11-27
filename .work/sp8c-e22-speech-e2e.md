# sp8c-e22-speech-e2e

## Goal
8C Task 22 (#801): the e2e `speech` scenario with the fork check, and `.github/workflows/speech-models.yml` (plan 8C, Task 22).

## Status
- `scripts/e2e/speech-lib.mjs` (+ test, passing), `speech-models.mjs`, `speech.mjs`, the workflow: written, not yet run end to end.
- Judge rulings (one Fable judge): to record in Task 22's As-built note.

## Next step
- Run `node scripts/e2e.mjs speech` with FIN_MODELS_DIR on a local merge of `sp8c-d18-stages` (Task 18 not on integration yet; ruling Q7: land after it).

## Blockers/questions
- Task 18 (#817) must land on integration before this lands.

## Last verification
- `node --test scripts/e2e/speech-lib.test.mjs`: 6/6.
