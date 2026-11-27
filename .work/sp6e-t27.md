# sp6e-t27: 6E Task 27, automatic refresh on vetted paths

## Goal
Refresh a vetted original that changed on disk by itself (plan 6E Task 27), via refreshOp (Task 26).

## Status
- refresh.ts (conditions 1-7, sweep, refreshable), refresh-wiring.ts (policy), refreshOp accept hook, preflight refreshable: written.
- media-refresh.test.ts: 20 tests, passed before the wiring edits.
- Wiring: media/wiring.ts bindRefresh + open sweep; bind in handler-ctx.ts and refresh in media/rpc.ts render deps still to do.

## Next step
Typecheck; bind policy in handler-ctx.ts; pass refresh to media.render deps (media/rpc.ts); review; gates; land.

## Blockers/questions
None.

## Last verification
vitest media-refresh 20/20 (before wiring); tsc not yet rerun.
