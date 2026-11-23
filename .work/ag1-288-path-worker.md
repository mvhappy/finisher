# ag1-288-path-worker

## Goal
#288: the CLI-home guard, its `inventoryWritable` folder and the plan/Q3a write check run in one
path worker thread per finisherd with a 1 s deadline, failing closed, never on the event loop.

## Status
- Path worker, job, thread and exit guard implemented; `permissions.ts` awaits one job per decision.
- Codex review round: per-job monotonic deadline from `run` (queue, load, run), late replies
  refused, unloaded workers stuck at `startMs`, in-flight jobs and running probes reported at exit,
  the job carries paths only (`guardInput`), threads get `env: {}`, writable roots spelled lazily.

## Next step
- Coordinator: run the agent suite (guard, permissions, path-rules, sandbox and workspace suites
  now reach the shared worker with a real platform).
- Later, out of scope here: #289 F3 and the final F2 (move `path-probe.ts`'s probes into the worker).

## Blockers/questions
- Owner to approve: the 137 exit status (also a healthy shutdown during a check or a load) and
  the `THREADS_ONLY` lint exemption (merge held).
- Exit: every in-flight job, loading or stuck worker and running probe is reported to `exit-guard.ts`;
  at exit it runs later listeners, then SIGKILL. For #289 F2: a stuck probe's pending pool request
  keeps the loop alive, so an exit-0 drain (`runMain` without a signal) still hangs.
- A job waiting for a load (first or replacement) is bounded by `START_MS` (10 s), then its 1 s
  from ready; `providerPermissions` and the sandbox prewarm. Synchronous work left: #530.
- `agent-path-rules-cap` line 63 (seen once at c77efd16d): its whole-JSON card is the probes'
  100 ms wait missed (`path-rules.ts` `spelled === null`), reproduced by a 200 ms clock jump;
  permissions.ts does not touch that path. Timing, pre-existing; the F2 move removes the wait.
- The CLI-home spy (`agent-claude-account.test.ts`) no longer sees the guard's calls through
  `providerPermissions` (they run in the worker thread).
- `serverWideRoots` still lists `workspace/` on the main thread when no `sessionRoots` are given
  (not the server's case: wiring passes them).

## Last verification
- tsc (src+test), check-file-size, check-agent-spawn, check-strip-types, check-module-escapes,
  check-worker-spawn pass. vitest (globalSetup cli-homes only): agent-path-worker 17/17 (3 runs;
  the 3 new tests fail on 844ad1380); workspace-capture, path-probe, cli-home(-patch),
  sandbox-seams, permissions 81/81.
