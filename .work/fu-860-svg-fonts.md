# fu-860-svg-fonts

## Goal
#860 (6F §14, Decision 16): the compositor provider draws checked SVGs (media.svgVerdict + raster worker) and the page's session measures captions with the project's pinned fonts. COMPOSITOR_BY_DEFAULT stays false.

## Status
- SVG path (svg-layers.ts), session fonts (session/fonts.ts, font-files.ts), mediaSvgVerdict on PreviewRpc/port/ws, spec §29 row 16 and §29.6 updated: done.
- Harness reel has no SVG; its captions stay unmeasured (autoFetch off, no test catalog), so compositor_provider_draws is not extended.

## Next step
- Parent: integrate with fu-860-caption-raster (spec row 16 / §29.6 lines may conflict).

## Blockers/questions
- none

## Last verification
- 2026-11-28: `pnpm --filter @finisher/preview test` 363 passed, 6 skipped; preview and harness tsc clean; `node scripts/gates.mjs` exit 0.
- Harness `specs/player.spec.ts` (Chromium, Electron, Electron open-codecs; SwiftShader-class Linux host): 12 passed.
