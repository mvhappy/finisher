# fu-l2-850-jobhost-scope (#850)

## Goal
e2e `library` and `workspace` pass on Linux.

## Status
- Cause: not fin-jobhost (both fail in a fresh scope too). The Linux-only `worker` and `agent` sandbox profiles block test plumbing: the overlay's open log (probe panics EACCES) and the workspace runner's steps/results outside the agent's grants.
- Fix: test-hooks `FIN_TEST_SANDBOX_WORKER_WRITE` (fin-sandbox worker profile, passed on by the spawner); workspace steps/gates in `<project>/.e2e/`, results in the session's TMPDIR. Fable ruling: Q1 hook (narrow), Q2 project + TMPDIR, Q3 no jobhost change; retry = backoff as designed.

## Next step
`land submit --lane l2 --task 850 --remote home --target sp4c-edit-breadth`, `land wait --timeout 90m`.

## Blockers/questions
None.

## Last verification
After the Opus review fixes: e2e library, workspace, plugin-code, agent pass in the T3 scope; fin-sandbox tests (204), clippy -D warnings (both feature sets), cargo fmt --check, pnpm regen (no diff) ok.
