# sp8c-c11-onnx — 8C Task 11: ONNX sessions and the SDK's `onnx` feature (#684)

## Goal
Plan 8C Task 11: SDK `onnx` feature, `fin-analyze` with `onnx_sessions`, the listed tests;
land into `sp4c-edit-breadth`.

## Status
- SDK onnx module, gates, fin-analyze sessions and tests committed; review findings fixed.
- A1 reference blessed on worker2 and taken; model rows 6/6 there; plan ticked (As-built).

## Next step
- gates.mjs, then land.

## Blockers/questions
- none

## Last verification
- `cargo test -p fin-plugin-sdk --features onnx` (lib, onnx, onnx_version, telemetry) PASS;
  clippy -D warnings (fin-analyze, SDK+onnx, all targets) PASS; crate-deps, runtime-libs gates
  and their tests PASS; check:crate-age PASS; worker2: FIN_REQUIRE_MODELS=1 fin-analyze 6/6.
