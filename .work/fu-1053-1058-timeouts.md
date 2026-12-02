# fu-1053-1058-timeouts

Goal: fix flaky #1053 (warm-review gate test) and #1058 (console stop test) at their cause.

Status: both fixes committed (one commit per issue); 10-round stress run under heavy in progress.

Next step: read stress results; merge origin/sp4c-edit-breadth; run both test files and `pnpm gates` under heavy; push; report to L3.

Blockers/questions: none.

Last verification: both files pass alone (48/48); gate test 6137 -> 157 ms, stop test 5027 -> 1875 ms.
