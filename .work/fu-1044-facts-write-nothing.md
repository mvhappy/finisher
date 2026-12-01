# fu-1044-facts-write-nothing

Goal: fix flaky #1044 (`render_facts::facts_write_nothing`) at the root cause, no retries or loosened check.
Status: cause found: the store's lease beat thread rewrites `.finisher/leases/<device>.beat` in the project folder every 5 s (heartbeat); a snapshot pair straddling a beat differs. facts/read write nothing.
Fix: `stored()` creates the store on a frozen lease clock; `beaten()` waits for its one beat before the first snapshot.
Next step: merge origin/sp4c-edit-breadth, fin-node render_facts tests, pnpm gates.
Blockers/questions: none.
Last verification: 10 rounds x 6 concurrent full render_facts runs under heavy: 60/60 ok, incl. a temp test idling 12 s between snapshots. Earlier: diag test watching the trees 40 s after `stored()`: only the beat file (every 5 s) and `lease.probe-*` (30 s) change; project.fdb never.
