# arch-348-fd-inherit

Goal: #348, family_test's worker sees only stdio whatever the test process inherited.
Status: cause reproduced; fix verified under flock (base fails, fixed 15/15); review next.
Next step: run the new test before and after the fix, under flock; review; full set; land.
Blockers/questions: none.
Last verification: 2026-11-20 under flock: base sleep_echo_and_flood fails [0,1,2,3]; fixed family_test 15/15; clippy, fmt clean.
