# fu-6f-t15-scheduler

## Goal
6F Task 15: the audio-clock scheduler (`packages/preview/src/clock/*`, `test/scheduler.test.ts`), Decision 15 / arch §27.2.

## Status
- Implemented and review fixes 1–7 applied; the 8 named tests and 6 extra rule tests pass.

## Next step
- Controller: merge into the 6F integration branch; Task 16's player drives `Scheduler.tick` per rAF.

## Blockers/questions
- Scan-out has no number in §27.2: taken as half the nominal refresh (`SCAN_OUT_FRACTION`), for Batch H to measure.

## Last verification
- 2026-11-26 (after review fixes): `pnpm --filter @finisher/preview test` 102 passed, 1 skipped; `tsc --noEmit` on all 4 preview tsconfigs clean; gates 57/57 before the fixes.
