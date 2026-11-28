# fu-860-caption-raster

## Goal
#860 (6F §14): the browser compositor draws measured captions (fin-wasm, T0 with fin-captions).

## Status
- Built: `core/captions.rs` (requests over layers, nested children and track mattes; Captions
  source; RasterCache 32 MiB within 4 Mi px), wasm `Pictures` part pictures, word quads and
  nesting, `Session.captionRequestsJson`, `Compositor.setCaptions` and `setCaptionFonts`,
  `rasterCaption`, `captionRasterScale`; TS types in `packages/preview/src/captions.ts`.
- Scale rule and block placement: `fin_captions::raster_scale`, `CaptionRaster::shown` (native
  look worker and fin-wasm both call them); `fin_captions::raster_within` (lower pixel limit).
- Review findings B1, B2, O1–O6, O8 applied; O7 belongs to fu-860-svg-fonts.

## Next step
- Run on another host (owner decision: no builds on the merge-queue host): `node scripts/gates.mjs`
  if the run below did not pass, then fix whatever it finds.
- Provider wiring is fu-860-svg-fonts's (compositor-provider.ts, provider.ts DrawRequest):
  call order in `packages/preview/src/captions.ts`.

## Blockers/questions
- None.

## Last verification
- 2026-11-28: cargo test -p fin-wasm (182 pass), -p fin-captions (89 pass), -p fin-workers
  --features test-hooks --test media_captions --test media_look (6 + 33 pass); clippy -D warnings
  native (fin-captions, fin-wasm, fin-workers --all-targets) and wasm32 (fin-captions, fin-wasm)
  clean; build-wasm (main 11.0 MiB) + tests/node/t0.mjs 9/9 and build-wasm.test.mjs 17/17 pass.
