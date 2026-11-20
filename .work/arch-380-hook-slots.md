# arch-380-hook-slots

- Goal: #380 (first part): hooks-process slot_wait_counts_against_timeout independent of scheduling.
- Status: cause found (eight real 1 s hooks at a 1.5 s timeout: process start under load ate the
  0.5 s margin); fix: hold the eight slots directly; no slot by the deadline: never starts; a slot
  freed 2.9 s into 3 s: the call ends near 3 s, under 5.5 s (a deadline reset after the slot ends at
  5.9 s or later whatever the load; the mutation fails at 5966 ms). Reviews: no blockers.
- Next step: loop under load after the fix, full set on the combined flake head, land.
- Blockers/questions: none.
- Last verification: before: failed in a full pnpm test at load ~9; after: 2/2 alone, mutation caught.
