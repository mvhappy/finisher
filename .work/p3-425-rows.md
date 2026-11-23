# p3-425-rows

## Goal
#425: the agent and hook rows on Linux (owner 2026-11-23: hooks mandatory, land once sets pass
and hook start p95 <= 100 ms).

## Status
- Hook start latency measured (launcher p95 64.2 ms), spec 7 §27.6; namespace path #547.
- Hook row in READY (3ab46008b); agent row blocked by O11 (#551, #236).
- Reviewed by Fable (Codex at its usage limit): no blockers; optional points applied.
- Agent tests pinned to a host without the row, twins force it; per-harness twins (decision B).

## Next step
- Land; close #425 (agent row continues in #551).

## Blockers/questions
- Owner (#551): build O11 first (recommended), or land the agent row with toolchains under the
  home unreachable from confined sessions?

## Last verification
- Hook row: 138 files 3370 passed; fin-sandbox status 6; clippy clean; e2e hooks, claude,
  sandbox pass; gates 49/50 (#549, integration too). Both rows: e2e hooks failed (exit 126).
