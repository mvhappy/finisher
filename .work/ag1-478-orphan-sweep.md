# ag1-478-orphan-sweep

## Goal
Issue #478: under `direct` sandbox mode a process that `setsid`s away from its group is swept at
the sandbox's close, found by a per-box marker (`FIN_SANDBOX_SCOPE`) in its environment.

## Status
- Built: `apps/finisherd/src/sandbox/marked-sweep.ts` (Linux only), the marker in `openBox`'s env,
  the sweep in its release (direct or O5 CLI-direct), `assertSessionEnv`/`assertSpawnEnv` updated.
- Review round 1 addressed: Linux only (macOS `ps -E` mixes argv), marker-copy rationale in docs,
  sync recheck right before the kill, deadline inside scans, shared fd budget, EMFILE = incomplete,
  zombie-aware test helpers with start-time-checked cleanups.

## Next step
- Run the targeted vitest files on a less loaded host, then review and merge.

## Blockers/questions
- macOS direct mode keeps the escape until a structured env read (KERN_PROCARGS2 via fin-node).
- Follow-up: persist the marker beside `provider.pid` so `recoverAfterCrash` sweeps after a
  SIGKILLed finisherd (file a Gitea issue at merge).

## Last verification
- tsc (finisherd) and gate scripts timed out on the loaded host after the review fixes: re-run.
- NOT run: vitest files agent-marked-sweep, agent-sandbox, agent-sandbox-seams, agent-codex-auto.
