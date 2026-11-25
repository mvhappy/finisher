# l4-530-spell-worker (#530)

## Goal
Run the path rules' request-path resolution in the path worker with its deadline, no probe-then-walk
split, per-mount stuck set, no head-of-line blocking; folded-in sync calls off the loop.

## Status
- Open: coordinator re-check of the F1/F2 blocker fixes (snapshot capture, traced fs, prune guard).
- Open (residual, spec): person actions on project files and hook-config resolution stay on the loop.

## Next step
Report head SHA and outcomes to the coordinator.

## Blockers/questions
None.

## Last verification
See the latest commit message and the coordinator report (fast config; ENGINE_BUSY tests run with
home/fu-363-sweep-busy merged locally, not pushed).
