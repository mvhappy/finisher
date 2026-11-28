# l4-861-windows

## Goal
Fix #861's Windows-only failures: fin-store's lease/branch targets and fin-wasm
`lottie_golden_is_the_look_workers`. The TS half is lane p3b's (split agreed 2026-11-28);
p3b lands second with `--task 861`.

## Status
- Rust half done and queued without `--task`.
- Added: projects.test.ts 'removed while it opens' expected no release on Windows; stale since
  on-demand leases (failed open takes none). Now expects the close's record unchanged.

## Next step
- Verify that case on Windows (PC: needs a ~75 min slot to build fin-node), then resubmit.
- Land; then tick the fin-store/fin-wasm half in #861's body.

## Blockers/questions
- None.

## Last verification
- Windows (release): full fin-store 1517/1517 (118 suites, before the last clippy-only
  commits); touched targets 313/313 and lottie_frame 8/8 at head; clippy -D warnings clean
  (fin-store, fin-probe, all targets).
- Linux: touched fin-store targets 349/349, lottie_frame 8/8, fin-probe 147; clippy, fmt clean.
- Linux: apps/finisherd projects.test.ts 33/33 (test-hooks build); finisherd tsc clean.
