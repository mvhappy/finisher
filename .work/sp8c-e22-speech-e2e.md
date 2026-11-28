# sp8c-e22-speech-e2e

## Goal
8C Task 22 (#801): the e2e `speech` scenario with the fork check, and `.github/workflows/speech-models.yml` (plan 8C, Task 22).

## Status
- Ready: built, plan box ticked, As-built note with the judge's rulings; step 6 built against Task 18 as pushed (home/sp8c-d18-stages 3e4af0a29).
- Review (one Opus reviewer) done; every finding fixed (none rejected).

## Next step
- When the coordinator sends #817's merge SHA: merge integration, rerun `node scripts/e2e.mjs speech` (FIN_MODELS_DIR, TMPDIR on the store's disk), land, `tasks done 801`, clean up.

## Blockers/questions
- Task 18 (#817) must land on integration before this lands (judge ruling Q7).
- The workflow needs the repository variable `FIN_ORT_BACKUP` on GitHub (#791); it has not run yet.

## Last verification
- `FIN_REQUIRE_MODELS=1 TMPDIR=<store's disk> node scripts/e2e.mjs speech` on a local merge of sp8c-d18-stages: ok in 84.9 s after the review fixes.
- `node --test scripts/e2e/*.test.mjs scripts/e2e.test.mjs` 120/120; `pnpm regen` no diff; `node scripts/gates.mjs` 59/59.
