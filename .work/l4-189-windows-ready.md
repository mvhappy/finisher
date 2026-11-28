# l4-189-windows-ready

## Goal
#189: validate and fill the Windows rows of `fin_sandbox::status::READY` (agent, worker, hook),
or record why not (spec 7 §25.4) with a guard keeping `local.key` out of an agent's reach.

## Status
- worker: escape_windows probe `spawn` no longer opens NUL (windows-2025 CI failure, #228).
- agent: not fillable as is (O10 keeps CLI sessions `direct`); owner asked (A/B/C), lane-msg 12522.
- hook, worker: Windows validation runs pending (PC queue: p3b, lane b, then this branch).

## Next step
- PC run: fin-sandbox test-hooks suites with FIN_TEST_SANDBOX_READY=hook,worker; fin-workers
  host_*_windows; finisherd hooks/sandbox vitest subset; hook start p50/p95 direct vs launcher.

## Blockers/questions
- Owner: Windows agent guard option (A AppContainer, B restricted token, C accept).

## Last verification
- `cargo check --target x86_64-pc-windows-gnu -p fin-sandbox --tests --bins --features test-hooks` ok.
