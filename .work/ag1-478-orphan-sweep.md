# ag1-478-orphan-sweep

## Goal
Issue #478: under `direct` sandbox mode a process that `setsid`s away from its group is swept at
the sandbox's close, found by a per-box marker (`FIN_SANDBOX_SCOPE`) in its environment.

## Status
- Built: `apps/finisherd/src/sandbox/marked-sweep.ts`, the marker in `openBox`'s env, the sweep in
  its release (direct or O5 CLI-direct, off Windows), `assertSessionEnv`/`assertSpawnEnv` updated.
- Tests: `agent-marked-sweep.test.ts`; direct control flipped in `agent-sandbox.test.ts`;
  `native_command_orphan_swept` and `marker_reaches_codex_command_env` in `agent-codex-auto.test.ts`.

## Next step
- Review, then merge into the integration branch.

## Blockers/questions
- macOS `ps -E` showing same-uid environments is unverified (no Mac run).
- Follow-up: persist the marker beside `provider.pid` so `recoverAfterCrash` sweeps after a
  SIGKILLed finisherd (file a Gitea issue at merge).

## Last verification
- tsc (finisherd) passed; check-file-size, cloud-imports, agent-spawn, worker-spawn, strip-types passed.
- NOT yet run to completion: the targeted vitest files (cargo build starved on a loaded host).
