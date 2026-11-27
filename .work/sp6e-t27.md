# sp6e-t27: 6E Task 27, automatic refresh on vetted paths

## Goal
Refresh a vetted original that changed on disk by itself (plan 6E Task 27), via refreshOp (Task 26).

## Status
- refresh.ts (conditions 1-7, sweep, refreshable), refresh-wiring.ts (policy), refreshOp accept hook, preflight refreshable: written.
- media-refresh.test.ts: 20 tests, passed before the wiring edits.
- Wiring done: media/wiring.ts bindRefresh + open sweep, handler-ctx.ts binds the policy, media/rpc.ts passes refresh to media.render.

## Next step
Review on claudeAgent_claude_oleh; fix; merge integration; targeted tests + gates on the merge; land.

## Blockers/questions
None.

## Last verification
tsc clean; vitest refresh, refresh-op, render-preflight, vetted: 93/93.
