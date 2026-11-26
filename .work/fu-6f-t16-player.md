# fu-6f-t16-player — 6F Task 16: the player core

## Goal
`@finisher/preview` player: `mount`/`mountFallback`, provider seam (server frames now, compositor
when Batch C lands), render worker, notices, `<video>` fallback; Task 16's TS and harness tests.

## Status
- TS core landed: player, provider, notices, render worker, rpc port bridge, audio output,
  server-frames and `<video>` fallbacks; `PreviewRpc` gains `mediaPcm`, `mediaPreviewFrames`.
- `fin-wasm` `Session.timelineJson`; `PREVIEW_UNSUPPORTED` typed in the media catalogue.

## Next step
- Harness: `harness/player-rows.ts`, `specs/player.spec.ts` (reel built by `fin`), run with
  smoke, decode, audio; then `node scripts/gates.mjs`.

## Blockers/questions
- none

## Last verification
- `pnpm --filter @finisher/preview test`: 184 passed, 1 skipped; tsc (3 configs) clean;
  `cargo test -p fin-wasm --test session` 8 passed; `FIN_REQUIRE_SERVER=1 cargo test -p fin-errors` ok.
