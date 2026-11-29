# fu-860-svg-fonts

## Goal
#860 (6F §14, Decision 16): the compositor provider draws checked SVGs (media.svgVerdict + raster worker) and the page's session measures captions with the project's pinned fonts. COMPOSITOR_BY_DEFAULT stays false.

## Status
- SVG path, session fonts, spec row 16: done; review findings B1, B2, S1-S4, Q3, O1, O2, O4 and the re-check (B1 verdict expiry, frame-keep test, O1 order, fonts close) applied.
- Harness reel has no SVG; its captions stay unmeasured (autoFetch off, no test catalog), so compositor_provider_draws is not extended.

## Next step
- Harness `specs/player.spec.ts` on a host with a GPU adapter or lavapipe (needs the wasm/preview builds and release fin, fin-node, make_fixture).
- Parent: integrate with fu-860-caption-raster (spec row 16 / §29.6 lines may conflict).

## Blockers/questions
- none

## Last verification
- 2026-11-29: `pnpm --filter @finisher/preview test` 391 passed; preview `tsconfig.json` and `tsconfig.harness.json` tsc clean; `node scripts/gates.mjs` all 60 passed.
- 2026-11-29: harness `specs/player.spec.ts` not run to the browser: all 12 (4 tests x 3 projects) fail in the reel fixture, `fin media proxy` `GPU_UNAVAILABLE {reason: noAdapter}` (host has no Vulkan ICD).
