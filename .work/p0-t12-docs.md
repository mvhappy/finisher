# p0-t12-docs (#978: P0 Task 12)

## Goal
- Finish P0 Task 12 ("P0b as built"): spec, plan and plugin handbook updates plus merged-integration verification.

## Status
- Stacked on `p0-t11-agents-debt` (#977), which is awaiting land on integration; review round 2 fixes pending re-check.

## Next step
- Rebase onto integration once #977 (`p0-t11-agents-debt`) lands.
- Run `pnpm gates` and `pnpm e2e -- fork deletion render agent` on merged integration after #977 lands; record the runs in the plan, tick Task 12 and flip fc §8.1 row P0's P0b status to done.

## Blockers
- Waiting for #977 (`p0-t11-agents-debt`) to land on integration.

## Last verification
- `node scripts/check-commit-messages.mjs`, `node scripts/check-private-door.mjs`, `node --test scripts/check-private-door.test.mjs`, `node scripts/check-file-size.mjs` (full `pnpm gates` and `pnpm e2e` deferred until #977 lands).
