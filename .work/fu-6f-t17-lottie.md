# fu-6f-t17-lottie

## Goal
6F Task 17: Lottie layers through dotlottie-web 0.82.1 in the Lottie worker; frame rule, slot
JSON and text-slot images shared with native (one definition); off until Task 18 (`enabled`).

## Status
- Review round 1 fixed: B1 (Task 9 hand-off in the plan; host close; rpc method), B2 (shared
  `lottie::frame` budget), B3 (vendored notices + gate), O1–O7 and the contract types.

## Next step
- Landing: Lane C edits `crates/fin-wasm/Cargo.toml`, `bindings/mod.rs` and the export list in
  `scripts/build-wasm.test.mjs` (integration added `schemaVersion` in f4894a232): keep both sides.
  Then `node scripts/build-wasm.mjs` and the verification below again.

## Blockers/questions
- None.

## Last verification (2026-11-27)
- cargo test fin-graphics --features lottie 132, fin-wasm 154, fin-workers lotti 8 +
  media_lottie/media_template_check 27: pass. clippy -D warnings (graphics ±lottie, wasm host and
  wasm32, workers): clean.
- Full preview vitest 21 files / 209 tests; finisherd template-verdict + contracts 29 / 235: pass.
- tsc preview (3 configs) + finisherd: clean. harness lottie 3/3. regen: fixpoint, no diff.
- gates.mjs 58/58; build-wasm main 13,782,992 B (budget 14,680,064).
