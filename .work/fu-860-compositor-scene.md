# fu-860-compositor-scene

## Goal
#860 last part: measured captions in the compositor provider, composite GPU time
(timestamp queries), §14's scene as a compositor budget row, spec §14/§29/§30.5.

## Status
- Done: captions (compositor-captions.ts), GPU timing (fin-compositor timing.rs,
  fin-wasm setGpuTiming/takeGpuTimes), scene row (harness/scene.ts, specs/scene.spec.ts),
  spec text. COMPOSITOR_BY_DEFAULT left false (owner's call).

## Next step
- Lane b review; then land.

## Blockers/questions
- None.

## Last verification
- 2026-11-29, Apple M4: preview unit tests, tsc (4 tsconfigs), fin-compositor gpu_timing,
  harness player.spec + scene.spec in 3 shells (18 passed). Composite GPU p95 1.78-2.70 ms,
  timestamp-query available everywhere.
