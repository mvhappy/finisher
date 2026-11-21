# sp7h-c: 7H Task 9 (Claude Code runner) and Task 13 (CI e2e)

## Goal
Plan docs/superpowers/plans/2026-11-17-sub-project-7h-eval-harness.md Tasks 9 and 13, landed as one review unit on sp4c-edit-breadth. Tracker: issue #168; Task 9 notes #403.

## Status
- Batches A and B landed (c7169f4c, fa21ebb72)
- Task 6 is #402: after U2 stage 1 lands (migration number follows u2-s1's DB 11)
- Task 10 waits on 7E-2 Task 13 (Codex plan-limit code); Task 12 on 8C transcripts and word addressing
- Task 13 merged (a87f704e): scripts/e2e/eval.mjs, alone and full pnpm e2e pass; 19-22 s
- Task 9 running (sp7h-t9-claude)
- Gap: `pnpm eval report` takes no --root (cli.ts); e2e calls main() in-process

- Before each push: overlap check vs home arch-*/d6-*/land-* (owner's architecture session); none on 2026-11-21 01:15 CET

## Next step
Merge 9 and 13; fresh review; full set; land. Then Task 14 (docs).

## Blockers/questions
- PAUSED by owner (2026-11-21 ~01:50 CET): Tasks 9 and 13 left to finish; start nothing new until resume
- On resume: agree with the U2 audit coordinator (olhapi-t3code) who writes U2 Q11's packages/eval change (device tag after project.create, substituted into setup/oracle/task.json; retag the matchesReplay scratch project); fin-eval unchanged

## Last verification
- none yet
