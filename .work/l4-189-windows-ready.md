# l4-189-windows-ready

## Goal
#189, the Windows rows of `fin_sandbox::status::READY`: validated on Windows 11, none filled
(worker #870, hook over #190's p95, agent out by owner); the agent CLI tree restricted as
defence in depth (owner options B and (d)); a boundary design note (spec 7 §25.7).

## Status
- READY unchanged. Spec 7 §25.3/§25.4/§25.7/§27.6 record the run and the residuals.
- Second review's fixes applied (marker SID, desktop assertion, impersonation test, docs).

## Next step
- Land: `land submit --lane l4 --remote home` (no --task: lane a's macOS rows share #189).
- Windows re-check owed when the PC is free: `restricted_windows` (desktop assertion, the
  impersonation case) and `secret_windows` with the final marker; a real CLI turn in the tree.
- `fin` online tests on Windows (23 media/library failures, SHM_REFUSED, sandboxed=true) need a
  baseline run at the integration tip to attribute.

## Blockers/questions
- Owner: am-qb-bash-unconfined (lane a asks); recorded as a pending residual.

## Last verification
- Windows 11: restricted_windows 6+1 ignored, secret_windows 3, pipe_server 12, container_windows
  20, escape_windows 10/11 (credential control, host session), vitest set 151 passed.
- Linux: clippy -D warnings (windows-gnu: fin-sandbox, fin-shm, fin-workers tests); fin-sandbox
  test-hooks suites ok; vitest set 94 passed; pnpm gates (worker2): fmt fixed in e4eff8c67.
