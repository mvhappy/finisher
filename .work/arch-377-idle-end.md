# arch-377-idle-end

- Goal: #377: agent-claude-resume idle-close tests independent of scheduling.
- Status: cause found in code: the server records a CLI process's end (`provider-pid` `last`) in
  `child.exited`, which resolves only after the process's report stream closes
  (`sandbox/launch.ts`), so it can come after the kernel reaped the process; the tests waited for
  the pid to leave `/proc` and then read `lastEnd` (and prompted). Measured gap at idle: 0.3 ms;
  not reproduced in 10 runs beside a full pnpm test. Fix: wait for the end record too.
- Next step: run the file under load, review, land.
- Blockers/questions: none.
- Last verification: none yet.
