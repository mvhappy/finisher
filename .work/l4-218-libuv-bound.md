# l4-218-libuv-bound

## Goal
#218 NODE-10: one shared limiter (budget, lanes, one deadline, stuck places) for every fs call
on a user's path in finisherd; fin-probe's permit lets go of a holder stalled past its hold.

## Status
- Re-check of 44da7237c addressed (B1 mount points, B2 folder marking on every mount, S1
  relink within 25 s, N1 copy deadlines 25 s, N2 no folder at/above home); awaiting review.

## Next step
Coordinator review.

## Blockers/questions
- None.

## Last verification
- pnpm --filter finisherd typecheck: clean.
- vitest (root config) on the affected files: results in the commit after this one's report.
