# sbx-189-macos-worker

## Goal
#189: the macOS `worker` row of `fin_sandbox::status::READY`.

## Status
- Done: VideoToolbox mach services + IOSurfaceRootUserClient; helper files as Seatbelt literals; host_sandbox.rs on macOS; VT decode/encode tests under the profile.
- READY row NOT filled (spec 7 §25.4 says why).

## Next step
- Explain media-svg-check "byte-identical near-cap files" under the profile (pass kept: confined peak reported <= 512 MiB for a 600 MiB peak).
- Pin warm-review H1/H2 to a host without the worker profile where perJobGrants is false, with a twin.
- Then add (Worker, Macos) + tests/status.rs + sandbox-status.test.ts mirror + e2e sandbox.mjs; run media e2e (look, proxy, render, preview, listen, layers, reel, sandbox).

## Blockers/questions
- Owner: warm kinds run cold on macOS under the profile (no per-job grants; Seatbelt sandbox extensions could provide them). Accept as residual, or build per-job grants first?

## Last verification (2026-11-28, macOS 27, M4)
- cargo test -p fin-sandbox --features test-hooks: all pass (row off).
- fin-workers self_sandbox_macos 9/9, host_sandbox 6/6 (FIN_REQUIRE_GPU=1).
- clippy -p fin-sandbox -p fin-workers --all-targets -D warnings: clean.
