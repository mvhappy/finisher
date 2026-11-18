# audit-m: Batch M, agent rule hygiene

## Goal
- AGENT-5: file-tool path rules matched on the normalised path (spec agent §7.4 "User path rules").
- AGENT-6: a spawned child keeps to its parent's harness/provider unless a person starts it.

## Status
- AGENT-5: tests (test/agent-path-rules.test.ts) and fix (src/agent/path-rules.ts) written; red/green run pending.
- AGENT-6: test (test/agent-child-harness.test.ts) written; fix in planner.ts pending.
- Spec §6.3 and §7.4 written.

## Next step
- Run both test files red, then green; full set; merge home/sp4c-edit-breadth; push.

## Blockers/questions
- none

## Last verification
- tsc --noEmit (apps/finisherd): clean.
