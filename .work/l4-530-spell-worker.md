# l4-530-spell-worker (#530)

## Goal
Run the path rules' request-path resolution in the path worker with its deadline, no probe-then-walk
split, per-mount stuck set, no head-of-line blocking; folded-in sync calls off the loop.

## Status
- Open: coordinator re-review of the review-fix commits (items 1-9 of the Opus review).

## Next step
Report head SHA and outcomes to the coordinator.

## Blockers/questions
None.

## Last verification
tsc clean; path/permission/overlap/builtin suites pass (fast config, no fin-node rebuild).
