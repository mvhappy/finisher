# arch-348-fd-inherit

Goal: #348, family_test's worker sees only stdio whatever the test process inherited.
Status: cause found (a flock wrapper's lock fd 3 without close-on-exec reaches cargo, the test binary and the raw harness spawn); harness fix written, not yet run.
Next step: run the new test before and after the fix, under flock; review; full set; land.
Blockers/questions: none.
Last verification: flock gives its command fd 3 (probe); not yet run.
