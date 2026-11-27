# fu-6f-t16-player — 6F Task 16: the player core

## Goal
`@finisher/preview` player: `mount`/`mountFallback`, provider seam (server frames now, compositor
when Batch C lands), render worker, notices, `<video>` fallback; Task 16's TS and harness tests.

## Status
- Done; review findings B1–B4 and optionals 1, 3–9 fixed; optional 2's golden half dropped
  (no committed look output for these layers; the reel row checks live look skips).

## Next step
- Controller: re-review, land into `sp4c-edit-breadth`. Compositor provider: one more entry in
  `render-worker.ts` `WORKER_PROVIDERS` when 6F Task 9 lands.

## Blockers/questions
- Flaky outside this diff: `test/pcm-ring.test.ts` "appends never refuse a reader …" (Task 14's
  two-thread test), `refused: 1` of ~90–120k reads, about 1 run in 3 to 8.

## Last verification
- preview vitest 193 passed (pcm-ring flake aside); tsc ×3 clean; gates 57/57.
- Harness player/smoke/decode/audio, all three projects: 47 passed, 1 skip by design.
- `cargo test -p fin-wasm --test session` 8 ok; `cargo clippy -p fin-wasm --all-targets -D warnings` clean.
