# p3-425-rows

## Goal
#425: the agent and hook rows on Linux (owner 2026-11-23: hooks mandatory, land once sets pass
and hook start p95 <= 100 ms).

## Status
- Hook start latency measured (launcher p95 64.2 ms), spec 7 §27.6; namespace path #547.
- Hook row in READY (uncommitted until checks pass); agent row blocked by O11 (#551, #236).
- Agent tests pinned to a host without the row, twins force it; per-harness twins (decision B).

## Next step
- Targeted checks (138-file vitest set, e2e hooks/claude/sandbox, fin-sandbox, gates); review;
  commit `feat(sandbox): enable hook on linux`; land; comment #425 (agent row → #551).

## Blockers/questions
- Owner (#551): build O11 first (recommended), or land the agent row with toolchains under the
  home unreachable from confined sessions?

## Last verification
- Both rows on: 138 files 3164 passed, 7 failed (all pinned/twinned since); e2e claude ok,
  hooks failed on the agent row (exit 126, node under the home).
