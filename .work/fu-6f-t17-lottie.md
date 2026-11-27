# fu-6f-t17-lottie

## Goal
6F Task 17: Lottie layers through dotlottie-web 0.82.1 in the Lottie worker; frame rule, slot
JSON and text-slot images shared with native (one definition); off until Task 18 (`enabled`).

## Status
- Review fixes in progress: B1 (Task 9 hand-off in the plan, host lifecycle, rpc method),
  B2 (shared `lottie::frame` budget), B3 (vendored notices + gate), O1–O7 written.

## Next step
- Verify one heavy step at a time (CARGO_BUILD_JOBS=4): fin-graphics, fin-wasm, fin-workers
  tests and clippy; build-wasm; full preview vitest; tsc x3; harness lottie; regen; gates.
- Landing: Lane C edits `crates/fin-wasm/Cargo.toml`, `bindings/mod.rs` and the export list in
  `scripts/build-wasm.test.mjs` (integration added `schemaVersion` in f4894a232): keep both sides.

## Blockers/questions
- None.

## Last verification
- texts_and_image_slots_share_one_frame_budget: fails with the split budget, passes with one.
- check-vendored-notices: 6 tests pass; the real repo passes.
