# sp7h-t8-guard: 7H Task 8 (subscription guard and session ledger)

## Goal
Decision 17 of plan 7H (with the 2026-11-18 agent-runtime agreement: gate on authMethod, costBasis belt check, plan-limit codes). Merge into sp7h-b.

## Status
- guard.ts, ledger.ts, run.ts (plan/run/resume moved out of drive.ts), server.ts scrub, record.ts plan-limit notice, process.rs planLimit
- Tests written: guard.test.ts (unit), guard-run.test.ts (fake harness)

## Next step
Build, regenerate eval-types.ts, run the tests and the gates.

## Blockers/questions
- none

## Last verification
- tsc only (generated types pending a build)
