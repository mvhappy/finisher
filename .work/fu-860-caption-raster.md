# fu-860-caption-raster

## Goal
#860 (6F §14): the browser compositor draws measured captions (fin-wasm, T0 with fin-captions).

## Status
- Built: `core/captions.rs` (requests, Captions source, RasterCache 32 MiB), wasm `Pictures`
  part pictures, word quads and nesting, `Session.captionRequestsJson`, `Compositor.setCaptions`
  and `setCaptionFonts`, `rasterCaption`; TS types in `packages/preview/src/captions.ts`.
- `caption_raster_t0` real (tests/support/caption_t0.rs, golden captions.json); Node T0 check
  `caption_rasters_equal_under_wasm` in tests/node/t0.mjs.

## Next step
- Provider wiring is fu-860-svg-fonts's (compositor-provider.ts, provider.ts DrawRequest):
  call order in `packages/preview/src/captions.ts`.

## Blockers/questions
- None.

## Last verification
- 2026-11-28: cargo test -p fin-wasm (181 pass, 0 ignored); clippy native --all-targets and
  wasm32 -D warnings clean; build-wasm (main 11.0 MiB) + tests/node/t0.mjs all ok, captions
  included; node scripts/gates.mjs all 60 passed.
