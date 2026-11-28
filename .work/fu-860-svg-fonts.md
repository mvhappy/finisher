# fu-860-svg-fonts

## Goal
#860 (6F §14, Decision 16): the compositor provider draws checked SVGs (media.svgVerdict + raster worker) and the page's session measures captions with the project's pinned fonts. COMPOSITOR_BY_DEFAULT stays false.

## Status
- SVG path, session fonts, spec row 16: done; review findings B1, B2, S1-S4, Q3, O1, O2, O4 applied.
- The provider's asset table (kinds, sizes, SVG fingerprints) is the project's at open: a kept SVG verdict is asked again on a fingerprint change only as far as the provider sees one (otherBytes catches a changed pass).
- Harness reel has no SVG; its captions stay unmeasured (autoFetch off, no test catalog), so compositor_provider_draws is not extended.

## Next step
- Run on another host (this one is the merge queue's): `node scripts/gates.mjs`; harness `specs/player.spec.ts` (needs the wasm/preview builds and release fin, fin-node, make_fixture).
- Parent: integrate with fu-860-caption-raster (spec row 16 / §29.6 lines may conflict).

## Blockers/questions
- none

## Last verification
- 2026-11-28: `pnpm --filter @finisher/preview test` 381 passed, 6 skipped; preview `tsconfig.json` and `tsconfig.harness.json` tsc clean; `check-file-size.mjs` ok.
- Not run here: `node scripts/gates.mjs`, harness `specs/player.spec.ts`.
