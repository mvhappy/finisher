# arch-348-fd-inherit

Goal: #348, family_test's worker sees only stdio whatever the test process inherited.
Status: reviewed (no blockers; two should-fixes applied); full set run; landing.
Next step: land.
Blockers/questions: none.
Last verification: 2026-11-20 full set: sleep_echo_and_flood passes in the workspace run; failures only #381 (EAGAIN) and a stale-fin agent-attribution test (23/23 on rerun); after the review fixes family_test 15/15 under flock, clippy clean.
