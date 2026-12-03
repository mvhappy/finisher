# p0-t12-docs (#978: P0 Task 12)

## Goal
- Record P0b as built in fc (§2.4, §2.5, §8.1, §8.2), the P0 plan (Tasks 8–12) and `docs/plugins/README.md` (fc §7.4).

## Status
- Docs updated on `p0-t12-docs` (stacked on `p0-t11-agents-debt`, #977).

## Next step
- Rebase onto integration once #977 (`p0-t11-agents-debt`) lands.
- Run `pnpm gates` and `pnpm e2e -- fork deletion render agent` on merged integration after #977 lands; record in the plan and tick Task 12.

## Blockers
- Waiting for #977 (`p0-t11-agents-debt`) to land on integration.

## Last verification
- `node scripts/check-commit-messages.mjs`, `node scripts/check-private-door.mjs`, `node --test scripts/check-private-door.test.mjs`, `node scripts/check-file-size.mjs` (full `pnpm gates` and `pnpm e2e` deferred until #977 lands).
