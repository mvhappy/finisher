# l4-530-spell-worker (#530)

## Goal
Run the path rules' request-path resolution (`spell`, the kernel walk) in the path worker with its
deadline; delete the probe-then-walk split; per-mount stuck set; no head-of-line blocking; then the
folded-in sync calls (writableNow, cli-overlap listing, sandbox overlap check).

## Status
- Done: `path-spell.ts` job in the worker (RequestPaths, portableNowAt); `path-probe.ts` deleted;
  pool of 4 threads; stuck places (SharedArrayBuffer trace, avoided calls, up-front `touchedBy`).
- Done: overlap check at start and on the providers line in the worker (`overlapRefusal`); writableNow needs no change (metadata only).

## Next step
Review the branch diff; report to the coordinator.

## Blockers/questions
None.

## Last verification
tsc clean; path/permission/overlap/detect suites pass (fast config); agent-grants,
agent-remember-lift, agent-sandbox fail only ENGINE_BUSY sweepMattes (known, other lane).
