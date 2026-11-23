# ag1-478-orphan-sweep

## Goal
Issue #478: under `direct` sandbox mode a process that `setsid`s away from its group is swept at
the sandbox's close, found by a per-box marker (`FIN_SANDBOX_SCOPE`) in its environment.

## Status
- Built: `apps/finisherd/src/sandbox/marked-sweep.ts` (Linux only), the marker in `openBox`'s env,
  the sweep in its release (direct or O5 CLI-direct), `assertSessionEnv`/`assertSpawnEnv` updated.
- Review rounds 1-2 addressed: Linux only, marker-copy rationale, synchronous /proc scan one fd at a
  time with the deadline checked per pid and again after the recheck, non-gone read errors (environ,
  stat, readdir, ancestor walk) make the scan or round incomplete, zombie-aware test helpers.

## Next step
- Run the targeted vitest files on a less loaded host, then review and merge.

## Blockers/questions
- macOS direct mode keeps the escape until a structured env read (KERN_PROCARGS2 via fin-node).
- Follow-up: persist the marker beside `provider.pid` so `recoverAfterCrash` sweeps after a
  SIGKILLed finisherd (file a Gitea issue at merge).

## Last verification
- check-file-size, check-agent-spawn passed; tsc timed out on the loaded host (even one file): re-run.
- NOT run: vitest files agent-marked-sweep, agent-sandbox, agent-sandbox-seams, agent-codex-auto.
