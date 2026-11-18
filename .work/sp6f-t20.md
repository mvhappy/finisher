# sp6f-t20 — 6F Task 20: harness page and Playwright runner

## Goal
Harness page + Playwright runner (Chromium, Electron, Electron + open-codecs ffmpeg); smoke specs pass on Linux.

## Status
- Review round 1 fixed (B1 macOS copy, B2 Linux WebGPU required, optional items). Smoke 17 passed, 1 skipped (Electron-only row on Chromium) via `pnpm --filter @finisher/preview harness -- smoke`.
- Done: preview vitest 7/7, tsc (src + harness), build-wasm test, 31 non-cargo gate scripts, npm-age.

## Next step
- Run the cargo steps of `scripts/gates.mjs` (clippy, wasm checks) once the disk has 25 GB free.
- Run `pnpm check:crate-age` (534 lookups; timed out at 250 s uncached; no crate changes in this branch).

## Blockers/questions
- Fixture-project generator (fixtures.ts) deferred to Task 13, the first spec that reads a project.
- Playwright's Electron launch flaked once under load 48; the fixture now retries it (3 attempts).

## Last verification
- Chromium, electron, electron-open-codecs: 6 rows each, FIN_GPU=software, no display (Ozone headless).
