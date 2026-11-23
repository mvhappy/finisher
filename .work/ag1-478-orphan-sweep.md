# ag1-478-orphan-sweep

## Goal
Issue #478: under `direct` sandbox mode a process that `setsid`s away from its group is swept at
the sandbox's close, found by a per-box marker (`FIN_SANDBOX_SCOPE`) in its environment.

## Status
- Built: `apps/finisherd/src/sandbox/marked-sweep.ts` (Linux only), the marker in `openBox`'s env,
  the sweep in its release (direct or O5 CLI-direct), `assertSessionEnv`/`assertSpawnEnv` updated.
- Review rounds 1-3 addressed: Linux only, own pid namespace only (`/proc/self` and `ns/pid`
  checks), marker-copy rationale, single-fd sync reads yielding every 64 pids, scan gets 60% of
  each round's budget, deadline rechecked before the kill, non-gone read errors make the scan or
  round incomplete, zombie-aware test helpers registered before any assertion.

## Next step
- Run the targeted vitest files on a less loaded host, then review and merge.

## Blockers/questions
- macOS direct mode keeps the escape until a structured env read (KERN_PROCARGS2 via fin-node).
- Follow-up: persist the marker beside `provider.pid` so `recoverAfterCrash` sweeps after a
  SIGKILLed finisherd (file a Gitea issue at merge).

## Last verification
- Round 3: tsc (finisherd), check-file-size, check-agent-spawn pass; vitest to run off this host.
- NOT run: vitest files agent-marked-sweep, agent-sandbox, agent-sandbox-seams, agent-codex-auto.
