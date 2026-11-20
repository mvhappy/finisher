# arch-377-idle-end

- Goal: #377: agent-claude-resume idle-close tests independent of scheduling.
- Status: cause found in code (review-corrected): `alive` is false once the CLI is a zombie, and the
  server records its end (`provider-pid` `last`) only when Node delivers the child's exit
  (`claude/adapter.ts` `tracked`); the tests read `lastEnd` (and prompted) as soon as `alive` was
  false. Measured gap at idle: 0.3 ms; not reproduced in 10 runs beside a full pnpm test. Fix: wait
  for the end record too, then assert `clean` (both tests).
- Next step: run the file under load, review, land.
- Blockers/questions: none.
- Last verification: none yet.
