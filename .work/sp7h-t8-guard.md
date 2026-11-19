# sp7h-t8-guard: 7H Task 8 (subscription guard and session ledger)

## Goal
Decision 17 of plan 7H (with the 2026-11-18 agent-runtime agreement: gate on authMethod, costBasis belt check, plan-limit codes). Merge into sp7h-b.

## Status
- Done: guard.ts, ledger.ts, run.ts, server.ts scrub and deep-run-folder fix, record.ts plan-limit notice, process.rs planLimit

## Next step
Coordinator: review and merge into sp7h-b; drop this file in the merge commit.

## Blockers/questions
- Task 9/10: readProviders (run.ts) untested until a CLI harness exists; Codex plan-limit code is a placeholder (7E Task 13)

## Last verification
- 2026-11-19: vitest packages/eval 125/125, tsc, check-file-size, check-generated-types, cargo test/clippy/fmt fin-eval, pnpm e2e rc=0
