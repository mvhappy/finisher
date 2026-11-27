# fu-6f-t9-canvas

## Goal
6F Task 9 (#807): `Picture::Texture`, canvas output, web warm, fin-wasm canvas/texture/planes bindings, the measured ingest, the compositor provider; review B1–B4 and optional items fixed.

## Status
- Stacked on fu-6f-t8-async-device; integration f74fe8050 merged (62feca863; Task 18: client Lottie on). Not merged into integration; coordinator lands after review, after Task 8.
- Compositor provider registered, off by default (`COMPOSITOR_BY_DEFAULT = false`, accepted); `PlayerOptions.providers` / e2e `FIN_PREVIEW_PROVIDER` picks it.

## Next step
- Review; land after Task 8. Rebuild dist/wasm after merging.
- The e2e scenario can only run with `--skip-build` until L4: its preview build stops on the wasm budget.

## Blockers/questions
- Wasm main build 15,479,316 B vs 14,680,064 budget (Task 8 head 15,069,585); L4's size profile not landed.
- external ingest not within T1 on SwiftShader (Chromium 36.7 dB; Electron leaves the texture invalid): `planes`; hosts (Tasks 24–25) measure real GPUs.

## Last verification (2026-11-27, review round)
- fin-compositor texture_picture 6/6, web_api 3/3 (FIN_T1_BYTES before digests), reference 24/24; fin-wasm 179 pass.
- clippy -D warnings native/parity/wasm32 clean; wasip1 check ok; preview vitest 236 pass.
- harness ingest 12/12 (3 shells); player 8/8 (Chromium, Electron).
- e2e preview --skip-build: compositor PASS (dissolve 0.32/1.72/2.74), serverFrames PASS (0.28/1.73/2.75).
- node scripts/gates.mjs: all 59 passed.
