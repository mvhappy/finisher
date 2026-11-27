# fu-6f-t21-parity — 6F Task 21, browser parity suites (#809)

## Goal
T1, T0 and sampling-rule parity in the browser (`harness t1 sampling`); handed back for review, not merged.

## Status
- Implemented and green in Chromium, Electron and Electron open-codecs (12 of 12); As-built note under Task 21.

## Next step
- Review; lane C lands it into integration after review.

## Blockers/questions
- none

## Last verification
- `pnpm --filter @finisher/preview harness t1 sampling` 12 passed; `harness player --project chromium` 4 passed (reel moved to `reel.ts`).
- clippy -D warnings native, wasm32, `--features parity` (both); `cargo check -p fin-compositor --target wasm32-wasip1 --features reference`.
- `cargo test -p fin-wasm --features parity`; fin-compositor `web_api`, `reference`, `texture_picture` on lavapipe; `node --test scripts/build-wasm.test.mjs` 17 passed.
- `node scripts/gates.mjs`: 58 of 59 passed, rustfmt failed; fixed with `cargo fmt`, `check-rust-fmt.mjs` re-run clean (full gates not re-run).
