# p3-425-rows

## Goal
#425: the agent and hook rows on Linux.

## Status
- Plan 7C Task 20 decided (Fable 2026-11-23): A1 (#190's p95 <= 100 ms binds the Linux hook
  row), B1 (process list), C1 (no widening; rows land independently).

## Next step
- Step 1: hook start latency on Linux, direct and launcher, 200 runs (and a fin: true hook).
- Step 2: full sets with FIN_TEST_SANDBOX_READY=agent,hook; per-row triage; pins and twins.

## Blockers/questions
- Owner (#425 comment): hook and agent rows mandatory on Linux? (1, rec.) both once full sets
  pass and hook p95 <= 100 ms; (2) agent only; (3) hold both.

## Last verification
- None yet (plan only).
