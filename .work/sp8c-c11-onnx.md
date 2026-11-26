# sp8c-c11-onnx — 8C Task 11: ONNX sessions and the SDK's `onnx` feature (#684)

## Goal
Plan 8C Task 11: SDK `onnx` feature, `fin-analyze` with `onnx_sessions`, the listed tests;
land into `sp4c-edit-breadth`.

## Status
- SDK onnx module, gates, fin-analyze sessions and tests committed; review findings fixed.
- Model rows and the A1 reference bless run on worker2 (this host: 11 GB RAM, too slow).

## Next step
- Take worker2's `a1-reference.json` (branch `sp8c-c11-a1ref`), rerun touched checks,
  As-built note + tick in the plan, land.

## Blockers/questions
- none

## Last verification
- `cargo test -p fin-plugin-sdk --features onnx` (lib, onnx, onnx_version, telemetry) PASS;
  clippy -D warnings (fin-analyze, SDK+onnx, all targets) PASS; crate-deps, runtime-libs gates
  and their tests PASS.
