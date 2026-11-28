# l4-861-windows

## Goal
Fix #861's Windows-only failures: fin-store's lease/branch targets and fin-wasm
`lottie_golden_is_the_look_workers`. The TS half is lane p3b's (split agreed 2026-11-28);
whoever lands second passes `--task 861`.

## Status
- Windows baseline at a6d91d116: 5 fin-store targets fail (copies_unmounted, integration_lease,
  lease_branch_folder, lease_store_branch_compact, newer_lease); the other 6 of #861 pass.
- Fixed: drive-type network flag, folder moves retried on Windows (tests), newer_lease names,
  fixture zips made-by Unix (lottie golden). All 5 + lib + lottie_frame pass on Windows.
- lease_store_branch_compact pending-gate test: failed once under load, passes alone.

## Next step
- 5x repeat run on Windows of integration_lease, lease_branch_folder, compact; then land.

## Blockers/questions
- None.

## Last verification
- Windows: fin-store --lib + 5 targets 353/353, fin-wasm lottie_frame 8/8.
- Linux: same fin-store targets 349/349, lottie_frame 8/8, fin-probe 147; clippy, fmt clean.
