# fu-6f-t16-player — 6F Task 16: the player core

## Goal
`@finisher/preview` player: `mount`/`mountFallback`, provider seam (server frames now, compositor
when Batch C lands), render worker, notices, `<video>` fallback; Task 16's TS and harness tests.

## Status
- Done; review B1–B4, optionals 1, 3–9, re-check N1 and O1–O4 fixed (optional 2's golden half
  dropped: no committed look output; the reel row checks live look skips).

## Next step
- Controller: re-review, land into `sp4c-edit-breadth`. Compositor provider: one more entry in
  `render-worker.ts` `WORKER_PROVIDERS` when 6F Task 9 lands.

## Blockers/questions
- none

## Last verification
- preview vitest 199 passed (×2, pcm-ring fix merged); tsc ×3 clean; gates 57/57.
- Harness player + smoke, all three projects: 26 passed, 1 skip by design.
