# fu-1044-facts-write-nothing

Goal: fix flaky #1044 (`render_facts::facts_write_nothing`) at the root cause, no retries or loosened check.
Status: done, ready to land. Cause: the lease beat thread rewrites the project folder's `.finisher/leases/<device>.beat` every 5 s; a beat between the two snapshots failed the comparison. facts/read write nothing (project.fdb never changed in a 40 s watch).
Fix: the test store's lease runs on a frozen clock; `beaten()` waits (scheduler event, `wait_attempts`) for its one beat before the first snapshot.
Next step: land (lane L3); close #1044 citing the merge commit.
Blockers/questions: none.
Last verification: 10 rounds x 6 concurrent full render_facts runs under heavy: 60/60 ok, incl. a temp test idling 12 s between snapshots; render_facts 34/34; pnpm gates: all 63 passed.
