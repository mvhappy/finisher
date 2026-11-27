# fu-6f-t21-parity — 6F Task 21, browser parity suites (#809)

## Goal
T1, T0 and sampling-rule parity in the browser (`harness t1 sampling`); handed back for review, not merged.

## Status
- Review round 1 fixed (B1, S1, optional 1–3) and integration merged; As-built note under Task 21 updated.

## Next step
- Re-review; lane C lands it into integration after review.

## Blockers/questions
- none

## Last verification
- After merging integration: `harness t1 sampling` 15 passed (3 shells); T0 meets all 85 reachable golden keys, 16 native-only named.
- clippy -D warnings native and wasm32, with and without `parity`; `cargo check -p fin-compositor --target wasm32-wasip1 --features reference`.
- `cargo test -p fin-compositor --test corpus_layers`; `cargo test -p fin-wasm --features parity` (182 passed); exporter re-run byte-identical; `node --test scripts/build-wasm.test.mjs` 17 passed.
- `node scripts/gates.mjs`: all 59 passed.
