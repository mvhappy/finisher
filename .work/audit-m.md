# audit-m: Batch M, agent rule hygiene

## Goal
- AGENT-5: file-tool path rules matched on the normalised path (spec agent §7.4 "User path rules").
- AGENT-6: a spawned child keeps to its parent's harness and provider (spec agent §6.3).

## Status
- Review fixes 1–9 committed test-first (red on 642c7589, green after); targeted suites green.

## Next step
- Full set on the merged head (flock -o, H=nproc/2), then ff sp4c-edit-breadth, close #222 #223.

## Blockers/questions
- 2026-11-18: full set not run; pc-worker at load ~390 until after the 22:30 night cutoff.
- macOS and Windows behaviour tested only over test/support/virtual-fs.ts, not natively.

## Last verification
- Merged home/sp4c-edit-breadth (746cacdb, docs and small fixes; tsc last run on be20d3a4); vitest agent-path-rules, child-harness,
  permissions, remember-lift, subagents, child-resume: green. Full set: not run.
