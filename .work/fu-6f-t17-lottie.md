# fu-6f-t17-lottie

## Goal
6F Task 17: Lottie layers through dotlottie-web 0.82.1 in the Lottie worker; frame rule, slot
JSON and text-slot images shared with native (one definition); off until Task 18 (`enabled`).

## Status
- Review round 1 and its re-check fixed (upload recipe + `lottie/upload.ts`; notices gate `texts`).

## Next step
- Landing: Lane C edits `crates/fin-wasm/Cargo.toml`, `bindings/mod.rs` and the export list in
  `scripts/build-wasm.test.mjs` (integration added `schemaVersion` in f4894a232): keep both sides.
  Then `node scripts/build-wasm.mjs` and the verification below again.

## Blockers/questions
- None.

## Last verification (2026-11-27)
- cargo test fin-graphics --features lottie 132, fin-wasm 155, fin-workers lotti 8 +
  media_lottie/media_template_check 27: pass. clippy -D warnings on all changed crates: clean.
- vitest: lottie-slots/host/upload, contracts, finisherd template-verdict/size-check/size-wait:
  pass. node --test check-vendored-notices: 8 pass. tsc (5 configs): clean. gates.mjs 58/58.
- build-wasm main 13,740,806 B (budget 14,680,064). Harness not re-run (worker code unchanged).
