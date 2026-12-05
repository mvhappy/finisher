# p3b-1107-group-kill (lane p3b handoff)

## Goal
- #1107: find the call that SIGKILLs the land check's own process group from a vitest worker, reproduce it in a test, fix it, land with `--task 1107`.

## Status
- Trace (#1107 comments 22461/22472, raw lines re-read): 188110 sends one single-pid SIGKILL (kill(pid) path) to node 188400 (not in the group), then ~8 ms later a pgrp walk of group 3589160 (vitest main, the leader). So a kill(0, 9) or kill(-<vitest main pid>, 9) from a node process in the group.
- Ruled out by reading: the JS group kills (launch.ts, fin-tool killTree, login-path; all on detached children), provider-pid sweep (live session rows only), marked-sweep (pid > 1, single kills), jobhost kill_pgid (pgid > 1), vitest (no group kill), Effect spawner (kills -child.pid only).
- Next: catch it in the act. Detectors: an LD_PRELOAD shim refusing native kill(0|-1|-own pgrp) and a NODE_OPTIONS --import wrapper of process.kill, both logging stacks; run the finisherd vitest suite under them on t3code.

## Next step
1. Build detectors, run suite on t3code under `heavy`, read the log.

## Blockers / questions
- None.

## Last verification
- None yet.
