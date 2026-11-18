# sp6f-t20 — 6F Task 20: harness page and Playwright runner

## Goal
Harness page + Playwright runner (Chromium, Electron, Electron + open-codecs ffmpeg); the six smoke specs pass on Linux.

## Status
- Smoke specs: 17 passed, 1 skipped (Electron-only row on Chromium), FIN_GPU=software, no display (Ozone headless).
- Written: packages/preview/harness/*, scripts/fetch-electron-ffmpeg.{mjs,d.mts,test.mjs}, build-preview.mjs harness step.

## Next step
- Finish the verify list: pnpm harness -- smoke, preview vitest, tsc, gates, FIN_REQUIRE_WASM build-wasm test; then push.

## Blockers/questions
- The fixture-project generator (fixtures.ts) is deferred to Task 13, the first spec that reads a project.
- Needs packages/fin-node built (`pnpm --filter @finisher/fin-node build`) for finisherd to start.

## Last verification
- playwright test -c harness/playwright.config.ts: 17 passed, 1 skipped.
