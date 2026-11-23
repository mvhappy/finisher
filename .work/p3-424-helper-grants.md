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
- Codex review; Linux full set; land. The row commit waits for the owner (below).

## Blockers/questions
- Owner (#424 comment, plan Task 19): NVIDIA/real-GPU rows before the worker row is mandatory?
  Options: (1, rec.) land with a residual + software fallback test; (2) hold for a real-GPU
  run; (3) add NVIDIA rows unproven.

## Last verification
- Job tests (vitest jobs + jobs-rpc): 326 passed with FIN_TEST_SANDBOX_READY=worker,plugin
  and 326 passed without.
- fin-sandbox (test-hooks) 191 ok; fin-workers host_sandbox 7 ok (FIN_REQUIRE_LANDLOCK=1);
  media_sandbox 10 ok (FIN_GPU=software FIN_REQUIRE_GPU=1 FIN_REQUIRE_LANDLOCK=1, lavapipe).
- clippy fin-sandbox/fin-workers all-targets clean; x86_64-pc-windows-gnu clean.
