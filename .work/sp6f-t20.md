# sp6f-t20 — 6F Task 20: harness page and Playwright runner

## Goal
Harness page + Playwright runner (Chromium, Electron, Electron + open-codecs ffmpeg); smoke specs pass on Linux.

## Status
- Review round 1 fixed (macOS copy keeps links, Linux requires WebGPU, harness hygiene items).
- Smoke 17 passed, 1 skipped; gates 42/42; preview vitest, tsc (both configs), ffmpeg script tests pass.

## Next step
- Run `pnpm check:crate-age` somewhere with time (534 crates.io lookups, over 10 min; this branch changes no lockfile).

## Blockers/questions
- Fixture-project generator (fixtures.ts) deferred to Task 13, the first spec that reads a project.
- The darwin copy path (distOf, verbatimSymlinks) is unit-tested but not run on macOS; open-codecs rows are skipped off Linux until Tasks 24-25.

## Last verification
- `pnpm --filter @finisher/preview harness -- smoke`: 17 passed, 1 skipped (FIN_GPU=software, no display).
- `node scripts/gates.mjs`: all 42 passed.
