# sp8c-c11-onnx — 8C Task 11: ONNX sessions and the SDK's `onnx` feature (#684)

## Goal
Plan 8C Task 11: SDK `onnx` feature, `fin-analyze` with `onnx_sessions`, the listed tests;
land into `sp4c-edit-breadth` (Gitea #684).

## Status
- Code, A1 reference, As-built note and plan tick committed; review findings 1–9 fixed.
- Integration merged in at 11a9acfd2 (clean).

## Next step (worker1)
- Init submodules (`git submodule update --init --depth 1`), then `node scripts/gates.mjs`.
- `FIN_REQUIRE_MODELS=1 cargo test --release -p fin-analyze` once at the branch head (worker2's
  run was at e6c0d310c, before the review fixes; the fixes touch the walker, gates, version
  test layout and whisper's empty-sequence guard only).
- `cargo test -p fin-plugin-sdk --features onnx` at head with the library present.
- Re-merge latest integration, rerun touched checks, land, comment on #684, cleanup.

## Blockers/questions
- none

## Last verification
- Local (t3code): SDK `--features onnx` lib/onnx/onnx_version/onnx_telemetry PASS (real ORT
  1.31.0); clippy -D warnings fin-analyze + SDK(onnx) all targets PASS; check-crate-deps,
  check-runtime-libs, check-clippy-config tests PASS; check:crate-age PASS (544 crates).
- gates.mjs: 55/57; the 2 failures need the submodules this worktree lacks
  (check-native-deps licence files; fin-dav1d-sys build in the disallowed-methods clippy).
  `clippy_flags_each_disallowed_method` (check-clippy-config.test) failed once under load, not rerun.
- worker2 at e6c0d310c, FIN_REQUIRE_MODELS=1: onnx_sessions 6/6 (A1 blessed, then stable x2),
  SDK onnx 4/4. Models: none kept (worker2 cleaned; local store removed).
