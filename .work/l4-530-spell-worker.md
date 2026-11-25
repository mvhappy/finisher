# l4-530-spell-worker (#530)

## Goal
Run the path rules' request-path resolution (`spell`, the kernel walk) in the path worker with its
deadline; delete the probe-then-walk split; per-mount stuck set; no head-of-line blocking; then the
folded-in sync calls (writableNow, cli-overlap listing, sandbox overlap check).

## Status
- Done: `path-spell.ts` job in the worker (RequestPaths, portableNowAt); `path-probe.ts` deleted;
  pool of 4 threads; stuck places (SharedArrayBuffer trace, avoided calls, up-front `touchedBy`).
- Open: folded-in items from #288/#289 (wiring.ts writableNow, cli-overlap.ts listing, sandbox.ts overlap).

## Next step
Inspect wiring.ts ~279, cli-overlap.ts ~174, sandbox.ts ~367; move user-path fs calls off-loop or bound them.

## Blockers/questions
None.

## Last verification
tsc apps/finisherd clean; 20 affected path/permission files pass (fast config, no fin-node rebuild);
agent-grants/agent-remember-lift fail only ENGINE_BUSY sweepMattes (known, other lane).
