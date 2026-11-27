# fu-6f-t17-lottie

## Goal
6F Task 17: Lottie layers through dotlottie-web 0.82.1 in the Lottie worker; frame rule, slot
JSON and text-slot images shared with native (one definition); off until Task 18 (`enabled`).

## Status
- Done and pushed; judge rulings (Q1–Q3, wasm budget) recorded in the plan's Task 17 "As built".

## Next step
- Landing: merge integration. Lane C (6F Tasks 8–9) edits `crates/fin-wasm/Cargo.toml`,
  `crates/fin-wasm/src/bindings/mod.rs` and the export list in `scripts/build-wasm.test.mjs`
  (integration added `schemaVersion` there in f4894a232): keep both sides' entries, never one list.
- After the merge: `node scripts/build-wasm.mjs` (budget 14 MiB), then re-run the verification below.

## Blockers/questions
- None.

## Last verification (2026-11-27)
- cargo test fin-wasm (153), fin-graphics --features lottie (131), fin-probe/container/media (534),
  fin-workers --bin lotti (8) and --test media_lottie, media_template_check (27): pass.
- clippy -D warnings, all targets: fin-graphics (lottie), fin-media, fin-probe, fin-container,
  fin-wasm (host and wasm32), fin-workers: clean.
- vitest: lottie-slots + lottie-host 7, template-verdict 3, contracts scopes/output: pass.
- harness lottie 3/3 (chromium, electron, electron-open-codecs); harness smoke 17 pass, 1 skip.
- tsc tsconfig/build/harness clean; check:npm-age clean; gates.mjs 57/57.
