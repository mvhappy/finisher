# fu-1024-status-event-flake

## Goal
Fix #1024: three finisherd tests waited on `expect.poll`'s 1 s for an asynchronous event; each now awaits a promise its subscriber resolves.

## Status
- Fixes committed (generated-results status event, server subscribe_during_commits, tx-dry-run a_reader_plans_a_commit); verified.

## Next step
- Merge into the parent branch; close #1024 after merge, citing the merge commit.

## Blockers/questions
- None.

## Last verification
- Delayed-delivery repro (1.5 s): before 0/3 pass per test, after 3/3 per test.
- FIN_STRICT_TIMING=1: 10/10 runs of the three files; beside 6 burners: 20/20.
- finisherd typecheck clean; `node scripts/gates.mjs`: 62/62 passed.
