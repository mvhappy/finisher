# fu-983-builtin-rules-flake

Goal: #983, agent-builtin-rules "a leading ~ is a folder of the workspace" flaky beside other files.

Status: fix committed. Cause: a rule folder's resolution (`path-folders.ts`) is waited for at most
100 ms on the system clock; past it the decision fails closed as late (CONFLICT decisionLate) where
the test expects RULE_DENIED. #530 removed the probe clock #741 held. Fix: `FolderClock` seam
(`useFolderClock`), held in this file (`test/support/folder-clock.ts`).

Next step: lane c lands it (not submitted to the queue here).

Blockers/questions: none.

Last verification: see the thread report (load-model run, 10x full-package run, strict run, land-check).
