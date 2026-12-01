# fu-1044-facts-write-nothing

Goal: fix flaky #1044 (`render_facts::facts_write_nothing`) at the root cause, no retries or loosened check.
Status: cause found: the store's lease beat thread rewrites `.finisher/leases/<device>.beat` in the project folder every 5 s (heartbeat); a snapshot pair straddling a beat differs. facts/read write nothing.
Next step: quiesce the beat before the snapshot (drop the committing store, reopen read-only path with no lease), then 10 runs under heavy, merge base, gates.
Blockers/questions: none.
Last verification: diag test watching the trees 40 s after `stored()`: only the beat file (every 5 s) and `lease.probe-*` (30 s) change; project.fdb never.
