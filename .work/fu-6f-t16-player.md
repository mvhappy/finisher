# fu-6f-t16-player — 6F Task 16: the player core

## Goal
`@finisher/preview` player: `mount`/`mountFallback`, provider seam (server frames now, compositor
when Batch C lands), render worker, notices, `<video>` fallback; Task 16's TS and harness tests.

## Status
- Done, ready for review and landing by the controller (not pushed).

## Next step
- Controller: review, land into `sp4c-edit-breadth`. Compositor provider: one more entry in
  `render-worker.ts` `WORKER_PROVIDERS` when 6F Task 9 lands.

## Blockers/questions
- Flaky outside this diff: `test/pcm-ring.test.ts` "appends never refuse a reader …" failed 1 of
  8 runs (`refused: 1` of ~119k reads); Task 14's two-thread test.

## Last verification
- preview vitest 185 passed (×7; one run hit the pcm-ring flake); tsc ×3 clean; gates 57/57.
- Harness player (chromium, electron, electron-open-codecs) 9/9; smoke/decode/audio 38 + 1 skip.
- `cargo test -p fin-wasm --test session` 8 ok; `FIN_REQUIRE_SERVER=1 cargo test -p fin-errors` ok.
