# sp7h-b: 7H Batch B (runner, Tasks 6-8)

## Goal
Plan docs/superpowers/plans/2026-11-17-sub-project-7h-eval-harness.md Batch B: trigger eval, eval server and run driver with resume, subscription guard. Land on sp4c-edit-breadth. Open notes from Batch A: issue #168 comment.

## Status
- Batch A landed (c7169f4c)
- Task 7 started before Task 6: the runner sends the eval tag only behind a flag until Task 6 lands (one-line switch + test then)
- Task 6: branch sp7h-t6-trigger from integration after 7E AM-0 lands (est. 2026-11-20/21); 7E-2 reviews; migration number after AM-0
- Task 7 runs on olhapi-t3code (fin-node build needs nasm/meson; the VM lacks them)
- Task 7 on sp7h-t7-runner: server/setup/drive/inputs/attempts/harness written, tests written, not yet run (build queued)

## Next step
Task 7; then Task 8; Task 6 when AM-0 lands; Task 11 (needs 7) can follow 7.

## Blockers/questions
- none

## Last verification
- none yet
