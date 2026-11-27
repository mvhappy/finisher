# fu-6f-t9-canvas

## Goal
6F Task 9 (#807): `Picture::Texture`, canvas output, web warm, fin-wasm canvas/texture/planes bindings, the measured ingest, the compositor provider; every review round's findings fixed.

## Status
- Task 8 (71ae3bb09) and L4's wasm profile (4a3ee565d) landed; integration b0bfdab99 merged (f0b359dfa). Ready to land.
- Compositor provider registered, off by default (`COMPOSITOR_BY_DEFAULT = false`, accepted); `PlayerOptions.providers` / e2e `FIN_PREVIEW_PROVIDER` picks it.

## Next step
- Coordinator lands; rebuild dist/wasm after merging.

## Blockers/questions
- external ingest not within T1 on SwiftShader (Chromium 36.7 dB; Electron leaves the texture invalid): `planes`; hosts (Tasks 24–25) measure real GPUs.

## Last verification (2026-11-27, landing set on f0b359dfa)
- wasm main 10,943,107 B, worklet 469,987 B (budget ok); build-wasm test 16/16; t0 node 7/7.
- fin-compositor 352 pass (web_api before digests 3/3); fin-wasm 179 pass; clippy native/parity/wasm32 and wasip1 check clean.
- preview vitest 306; e2e lib 21/21; harness ingest 12/12, player 8/8.
- e2e preview (no --skip-build): compositor PASS (0.32/1.72/2.74; pastSizeGate 56), serverFrames PASS (0.28/1.73/2.75).
- node scripts/gates.mjs: all 59 passed.
