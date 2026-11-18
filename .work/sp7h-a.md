# sp7h-a: 7H Batch A (foundations, Tasks 1-5)

## Goal
Plan docs/superpowers/plans/2026-11-17-sub-project-7h-eval-harness.md Batch A: tracker, fin-eval schema, fixtures and licence gate, checks, word F1 and process metrics, report. Land on sp4c-edit-breadth.

## Status
- Task 1 (skeleton): delegated, branch sp7h-t1-skeleton
- Tasks 2-5: not started (2, 3, 4 after Task 1; 5 after 3 and 4)
- Task 6 agreed with 7E-2: option (b), branch sp7h-t6-trigger cut from integration only after AM-0 lands (est. 2026-11-20/21 CET); 7E-2 reviews the diff before landing; take the agent store migration number after AM-0; add contract types beside AM-0's, no reordering
- Shared files: scripts/gates.mjs append-only (7E-2 may add a gate); TASKS.md new 7H section only

## Inputs from 7E-2 (2026-11-18)
- Task 4 pinned_columns: assert only the columns/kinds 7H reads exist (control.db grows: harness-decision node kind, approvals by "harness")
- Tasks 4/7 approvalsAsked: count person-facing cards only, not by "harness" rows
- Tasks 8-10 guard: gate on ProviderInfo.authMethod (claude.ai; chatgpt), not costBasis; refuse console/apiKey/amazonBedrock/unknown; costBasis stays the per-session belt check
- Stop-CLI codes: PROVIDER_RATE_LIMITED, Claude rateLimit notice (status not allowed*), Codex plan-limit code (name due from 7E Task 13)

## Next step
Merge Task 1, then start Tasks 2, 3, 4 in parallel.

## Blockers/questions
- none

## Last verification
- none yet
