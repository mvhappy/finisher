# sp7e2-amq6 — Task AM-Q6, review fixes (review @ 3b25cd83)

## Goal
Fix the review's blockers B1 (peer exited: fail open) and B2 (walk past MAX_WALK allowed),
should-fixes 1, 2, 4, the nits; file should-fix 3 as an issue. Test-first, one mutant each.

## Status
- Review tests written and committed (red run pending); implementation staged, not applied.
- Filed #242 (should-fix 3); noted liveRecords cost and Windows residuals on #241.

## Next step
- Red runs; implement the verdicts (`peerGone`, `walkTooDeep`, `noPeer`), the start pin at
  accept (Unix and pipe), the re-read of a vanished parent's child, the ticket audit row.
- Merge `home/sp4c-edit-breadth`; full verification; workspace `cargo test`; `pnpm e2e`.

## Blockers/questions
- none

## Last verification
- 3b25cd83: pnpm test 310/310, gates 40/40 (before the review)
