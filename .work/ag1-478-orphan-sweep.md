# ag1-478-orphan-sweep

## Goal
Issue #478: under `direct` sandbox mode a process that `setsid`s away from its group is swept at
the sandbox's close, found by a per-box marker (`FIN_SANDBOX_SCOPE`) in its environment.

## Status
- Built: `apps/finisherd/src/sandbox/marked-sweep.ts` (Linux only), the marker in `openBox`'s env,
  the sweep in its release (direct or O5 CLI-direct), `assertSessionEnv`/`assertSpawnEnv` updated.
- Review rounds 1-4 addressed: Linux only, own pid namespace only (`/proc/self`, one `NStgid`
  level equal to our pid, `ns/pid`), marker-copy rationale, single-fd sync reads yielding every
  64 pids, scan gets 60% of each round's budget and resumes at its cut, deadline rechecked before
  the kill, non-gone read errors make the scan or round incomplete, `SweepOutcome` logged at close
  when not `swept`/`none`, zombie-aware test helpers registered before any assertion.

## Next step
- Run the targeted vitest files on a less loaded host, then review and merge.

## Blockers/questions
- macOS direct mode keeps the escape until a structured env read (KERN_PROCARGS2 via fin-node).
- Follow-up: persist the marker beside `provider.pid` so `recoverAfterCrash` sweeps after a
  SIGKILLed finisherd (file a Gitea issue at merge).

## Last verification
- Round 4: agent-marked-sweep 15/15 (3 runs, globalSetup trimmed: submodules absent here), tsc,
  check-file-size, check-agent-spawn pass. Integration files (agent-sandbox, codex-auto) not run here.
- NOT run: vitest files agent-marked-sweep, agent-sandbox, agent-sandbox-seams, agent-codex-auto.
