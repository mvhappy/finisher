# fu-6f-t9-canvas

## Goal
6F Task 9 (#807): `Picture::Texture`, canvas output (`render_to_canvas`, bgra/rgba output pass), web warm, fin-wasm canvas/texture/planes bindings, the measured ingest, the compositor provider.

## Status
- Implemented, stacked on fu-6f-t8-async-device (10dda97c4). Not merged into integration; coordinator lands after review, after Task 8.
- Compositor provider registered but not the player's default (`COMPOSITOR_BY_DEFAULT = false`, `PlayerOptions.providers` picks it): captions, checked SVG and Lottie layers are not drawn in the client yet.

## Next step
- Review; land after Task 8. Rebuild dist/wasm after merging.
- When #806 lands: measure the 9.8 s dissolve for `provider compositor` (same frame, 1–2 frames off), add `compositor` to `PICTURE_TOLERANCE` in scripts/e2e/preview-lib.mjs, run `pnpm e2e -- preview` with provider compositor only; its Chromium launch needs `--enable-features=Vulkan --use-angle=swiftshader` (see As built).

## Blockers/questions
- Wasm main build 15,484,209 B vs 14,680,064 budget (before: 15,069,585); L4's size pass.
- Owner: make the compositor the default once captions/SVG/Lottie draw in the client (Tasks 10, 18)?
- external ingest unusable on SwiftShader (texture left invalid); hosts (Tasks 24–25) measure real GPUs.

## Last verification (2026-11-27)
- fin-compositor all suites on lavapipe pass; texture_picture 6/6; web_api 3/3 vs before digests; reference 24/24.
- fin-wasm 176 pass; build-wasm node 14/14; clippy native/wasm32 -D warnings clean; wasip1 check ok.
- preview vitest 225 pass; harness ingest 9/9 (3 shells); harness player 4/4 chromium; smoke/decode/lottie 26 pass 1 skip.
- node scripts/gates.mjs: all 58 passed.
