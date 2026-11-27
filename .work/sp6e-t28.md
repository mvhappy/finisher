# sp6e-t28: 6E Task 28, one-click refresh confirmed by a person

## Goal
RPC media.refresh (dry run, expect binding, keep, relink refused until OD2d's item.relink), fin asset refresh, console listing.

## Status
- contracts media-refresh.ts + rpc/media.ts rule; finisherd refresh-rpc.ts, rpc.ts handler, SESSION_REFUSED_RPCS; vetted.decline; refreshOp dryRun. Tests: media-refresh-rpc 12/12.
- OD2d recorded in the 6E plan.

## Next step
pnpm regen (queued on heavy lock); fin asset refresh (crates/fin) + output codes + exit-code parity; console listing; review; merge; gates; land. Then item.relink branch (schema after #728's 12->13).

## Blockers/questions
None.

## Last verification
tsc clean; vitest media-refresh-rpc 12/12, media-refresh 28/28.
