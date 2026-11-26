# fu-6f-t15-scheduler

## Goal
6F Task 15: the audio-clock scheduler (`packages/preview/src/clock/*`, `test/scheduler.test.ts`), Decision 15 / arch §27.2.

## Status
- Scheduler, presentation probe and display constants implemented; the 8 named tests and 3 extra rule tests pass.

## Next step
- Controller: merge into the 6F integration branch; Task 16's player drives `Scheduler.tick` per rAF.

## Blockers/questions
- Scan-out has no number in §27.2: taken as half the nominal refresh (`SCAN_OUT_FRACTION`), for Batch H to measure.

## Last verification
- 2026-11-26: `pnpm --filter @finisher/preview test` 99 passed, 1 skipped; `tsc --noEmit` on all 4 preview tsconfigs clean; `node scripts/gates.mjs` 57/57.
