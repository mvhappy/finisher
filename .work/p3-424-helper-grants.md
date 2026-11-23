# p3-424-helper-grants

## Goal
#424: the worker row on Linux: helpers mapped, the finisherd job tests pass with the row on,
full sets with FIN_TEST_SANDBOX_READY=worker, `feat(sandbox): enable worker on linux`.

## Status
- Plan 7C Task 19 decided (Fable 2026-11-23). Helper scope built (WorkerScope::Helper;
  refused on Windows and macOS); test kinds' files under in/ and out/; multi-process and
  unconfined-host tests pinned off with confined twins. #449's unused import fixed.
- This branch lands the mapping and tests with READY unchanged.

## Next step
- Codex re-review; Linux full set; land. The row commit waits for the owner (below).

## Blockers/questions
- Owner (#424 comment, plan Task 19): NVIDIA/real-GPU rows before the worker row is mandatory?
  Options: (1, rec.) land with a residual + software fallback test; (2) hold for a real-GPU
  run; (3) add NVIDIA rows unproven.

## Last verification
- After the review fixes (308b3e14c): job tests 330 passed with FIN_TEST_SANDBOX_READY=worker,plugin
  and 330 without; fin-sandbox (test-hooks) 193 ok; host_sandbox 7 ok (FIN_REQUIRE_LANDLOCK=1);
  clippy Linux, x86_64-pc-windows-gnu and aarch64-apple-darwin (CARGO_FEATURE_PURE=1) clean.
- media_sandbox 10 ok with lavapipe (before the fixes; rerun with the full set).
