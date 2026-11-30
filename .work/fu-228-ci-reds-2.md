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
- Paravirt GPU (orch c15571: allow the VM's classes): the next macOS run's 'Sandbox IOKit denials' step
  names them; then add them to sbpl.rs WORKER_IOKIT with a VM test, and record it in spec 7 §25.

## Blockers/questions
- None.

## Last verification
- codexo vitest 7/7 with rg, 6+1 skipped without (unfixed: 2 fail without rg); fin-workers cancel_ 12/12;
  svg_prepass_bounds native 24/24, wasm32-wasip1 builds (no wasmtime here to run it);
  e2e eval scenario 8/8 steps; land-plan tests 35/0.
