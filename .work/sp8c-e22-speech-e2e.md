# sp8c-e22-speech-e2e

## Goal
8C Task 22 (#801): the e2e `speech` scenario with the fork check, and `.github/workflows/speech-models.yml` (plan 8C, Task 22).

## Status
- Built; plan box ticked, As-built note with the judge's rulings written.
- Review (one Opus reviewer) done; every finding fixed (none rejected).

## Next step
- Land once Task 18 (#817, `sp8c-d18-stages`) is on integration, then rerun `node scripts/e2e.mjs speech`.

## Blockers/questions
- Task 18 (#817) must land on integration before this lands (judge ruling Q7).
- The workflow needs the repository variable `FIN_ORT_BACKUP` on GitHub (#791); it has not run yet.

## Last verification
- `FIN_REQUIRE_MODELS=1 TMPDIR=<store's disk> node scripts/e2e.mjs speech` on a local merge of sp8c-d18-stages: ok in 84.9 s after the review fixes.
- `node --test scripts/e2e/*.test.mjs scripts/e2e.test.mjs` 120/120; `pnpm regen` no diff; `node scripts/gates.mjs` 59/59.
