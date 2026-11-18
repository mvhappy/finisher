# audit-m: Batch M, agent rule hygiene

## Goal
- AGENT-5: file-tool path rules matched on the normalised path (spec agent §7.4 "User path rules").
- AGENT-6: a spawned child keeps to its parent's harness/provider unless a person starts it.

## Status
- AGENT-5: done (path-rules.ts; test red 10, green).
- AGENT-6: done (planner.ts childReach; test red 2, green).
- Spec §6.3 and §7.4 written.

## Next step
- Full set; merge home/sp4c-edit-breadth; push.

## Blockers/questions
- none

## Last verification
- tsc --noEmit (apps/finisherd): clean.
- vitest agent-path-rules, agent-child-harness, agent-permissions, agent-claude-permissions: 46 passed, 16 skipped (fake CLI absent).
