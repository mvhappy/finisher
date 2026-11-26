# l4-218-libuv-bound

## Goal
#218 NODE-10: one shared limiter (budget, lanes, one deadline, stuck places) for every fs call
on a user's path in finisherd; fin-probe's permit lets go of a holder stalled past its hold.

## Status
- Review of a35528e65 addressed (lanes, anonymous lane, one deadline from asking, folder
  marking, vetted fail-closed, nits); awaiting the coordinator.

## Next step
Coordinator review.

## Blockers/questions
- None.

## Last verification
- See the latest commit message and report.
