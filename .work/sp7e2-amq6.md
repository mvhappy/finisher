# sp7e2-amq6 — Task AM-Q6, review fixes (review @ 3b25cd83)

## Goal
Fix the review's blockers B1 (peer exited: fail open) and B2 (walk past MAX_WALK allowed),
should-fixes 1, 2, 4, the nits; file should-fix 3 as an issue. Test-first, one mutant each.

## Status
- Review fixes implemented: red then green per case; 7 mutants each fail their test.
- Filed #242 (should-fix 3); noted liveRecords cost and Windows residuals on #241.

## Next step
- Merge `home/sp4c-edit-breadth`; full verification; workspace `cargo test`; `pnpm e2e`.

## Blockers/questions
- none

## Last verification
- review fixes: the 5 touched vitest files 80/80; fin-node --test peer 6/6; tsc ok
