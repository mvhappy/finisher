# audit-m: Batch M, agent rule hygiene

## Goal
- AGENT-5: file-tool path rules matched on the normalised path (spec agent §7.4 "User path rules").
- AGENT-6: a spawned child keeps to its parent's harness and provider (spec agent §6.3).

## Status
- Review fixes 1–9 committed test-first (red on 642c7589, green after); targeted suites green.

## Next step
- Merge home/sp4c-edit-breadth, full set, land, close AGENT-5/6 issues (#222, #223).

## Blockers/questions
- macOS and Windows behaviour tested only over test/support/virtual-fs.ts, not natively.

## Last verification
- (pending for the review fixes)
