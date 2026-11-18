# sp7e2-t9r handoff

## Goal
XCUT-6: merge integration (`sp4c-edit-breadth`, 7D landed) into 7E Task 9R; keep
`homeOverlapProblem`; no `TODO(7E Task 9R)` markers left; land 9R as built.

## Status
- Integration merged (`9ec1131c`); XCUT-6 ticked.
- Review should-fix done: the fake's argv comes from `tests/fixtures/codex-argv.json`, which
  `agent-codex-launch.test.ts` keeps equal to `codexLaunch` (session and probe variants).
- Review nit done: no host name in the 9R row of TASKS.md.

## Next step
- Run the full set (fmt, clippy, cargo test, pnpm test, gates, e2e, sandbox:suite).

## Blockers/questions
- None.

## Last verification
- fin-agent-fakes tests and clippy 0; agent-codex-launch.test.ts 17/17.
