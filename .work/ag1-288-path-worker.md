# ag1-288-path-worker

## Goal
#288: the CLI-home guard, its `inventoryWritable` folder and the plan/Q3a write check run in one
path worker thread per finisherd with a 1 s deadline, failing closed, never on the event loop.

## Status
- Implemented test-first: `path-worker.ts` (client), `path-worker-thread.ts` (entry), `path-job.ts`
  (the job, shared with the in-process `PathEnv` path); `permissions.ts` awaits it.
- `sandbox.ts` `writableNow` returns the roots as given; the worker spells them (`bothSpellings`).
- `check-agent-spawn.mjs` exempts the two path-worker files (a thread, not a process).

## Next step
- Coordinator: run the agent suite (guard, permissions, path-rules, sandbox and workspace suites
  now reach the shared worker with a real platform).
- Later, out of scope here: #289 F3 and the final F2 (move `path-probe.ts`'s probes into the worker).

## Blockers/questions
- Owner to approve: the 137 exit status and the `THREADS_ONLY` lint exemption (merge held).
- Exit: a stuck worker is counted by `exit-guard.ts`, a probe past its wait is asked at exit
  (`stuckSource`); the `exit` event runs later listeners, then SIGKILL (137). For #289 F2: a stuck probe's pending pool
  request keeps the loop alive, so an exit-0 drain (`runMain` without a signal) still hangs;
  only `process.exit` reaches the guard. Moving the probes into the worker fixes it.
- `agent-path-rules-cap` line 63 (seen once at c77efd16d): its whole-JSON card is the probes'
  100 ms wait missed (`path-rules.ts` `spelled === null`), reproduced by a 200 ms clock jump;
  permissions.ts does not touch that path. Timing, pre-existing; the F2 move removes the wait.
- The CLI-home spy (`agent-claude-account.test.ts`) no longer sees the guard's calls through
  `providerPermissions` (they run in the worker thread).
- `serverWideRoots` still lists `workspace/` on the main thread when no `sessionRoots` are given
  (not the server's case: wiring passes them).

## Last verification
- Merged home/sp4c-edit-breadth (63394490a). tsc, check-file-size, check-agent-spawn (+ node test),
  check-strip-types, check-module-escapes pass. vitest (globalSetup cli-homes only): path-worker,
  workspace-capture, path-probe, cli-home 52/52; sandbox-seams, path-rules-cap pass.
