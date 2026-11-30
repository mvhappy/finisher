# fu-228-ci-reds-2

## Goal
#228: fix the reds GitHub ci 46349833691 (425dbd6ca, --no-fail-fast) showed on ubuntu and macos-15.

## Status
- Done here: wasm svg_prepass_bounds (no thread on wasip1), e2e eval runs its five structure tasks,
  jobhost perJobGrants on every enforced OS, codex probe's bwrap rules Linux-only, macOS orphan
  sweep either outcome, codexo rg steps need rg, render cancel tied to the last frame.
- Separate (Mac): AV1 VideoToolbox gate (av1_decode_available trusts VTIsHardwareDecodeSupported;
  65 macOS reds), eval codex.test.ts INTERNAL on macOS (8), paravirtual GPU under Seatbelt (4, orch call).

## Next step
- Land; then Windows' list when its job ends.

## Blockers/questions
- Orch: VM paravirtual GPU under the worker profile (skip in a VM vs allow the class).

## Last verification
- codexo vitest 7/7 with rg, 6+1 skipped without (unfixed: 2 fail without rg); fin-workers cancel_ 12/12;
  svg_prepass_bounds native 24/24, wasm32-wasip1 builds (no wasmtime here to run it).
