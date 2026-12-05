# p3b-1107-group-kill (lane p3b handoff)

## Goal
- #1107: find the call that SIGKILLs the land check's own process group from a vitest worker, reproduce it in a test, fix it, land with `--task 1107`.

## Status
- Trace (#1107 comments 22461/22472, raw lines re-read): 188110 sends one single-pid SIGKILL (kill(pid) path) to node 188400 (not in the group), then ~8 ms later a pgrp walk of group 3589160 (vitest main, the leader). So a kill(0, 9) or kill(-<vitest main pid>, 9) from a node process in the group.
- Ruled out by reading: the JS group kills (launch.ts, fin-tool killTree, login-path; all on detached children), provider-pid sweep (live session rows only), marked-sweep (pid > 1, single kills), jobhost kill_pgid (pgid > 1), vitest (no group kill), Effect spawner (kills -child.pid only).
- The 5 dead land runs all had test/jobs/* files running at death (jobs/kill.test.ts SIGKILLs a non-detached node engine child: fits the first event).
- Also ruled out: fin-sandbox reaper (launcher process, not node), jobhost spawn/pre-exec and watchdog client, every `process.kill` in apps/packages tests (none negative or computed to 0).
- Detectors (git-ignored archive/p3b-1107: LD_PRELOAD killshim.c + kill-guard.mjs via NODE_OPTIONS --import) refuse and log kill(0|-1|-own pgrp). 3 full vitest runs under them on the second build host: no group kill (kill.log never written). The 3 plugin-sdk failures there come from the --import under node's permission model (an artifact).
- Now looping 15x the correlated subset (test/jobs, agent-path-rules*, agent-path-worker*, diagnostics, sandbox-login-path) under the detectors there.

## Next step
1. Read the loop's kill.log (if empty: consider a vitest setupFile guard so the land check itself names the culprit); write a test reproducing the culprit; fix; Opus review (sandbox kill paths); land --task 1107.
2. Remove the p3b-1107-runs worktree and its target dir afterwards.

## Blockers / questions
- None.

## Last verification
- None yet.
