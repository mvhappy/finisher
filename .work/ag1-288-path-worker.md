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
- Exit: Node joins worker threads at exit, so `unref()` alone cannot let a process with a stuck
  worker exit; while one is stuck the `exit` event ends finisherd by SIGKILL (exit status lost).
  Confirm with the design reviewer. The existing `path-probe.ts` pool probes have the same hang.
- The CLI-home spy (`agent-claude-account.test.ts`) no longer sees the guard's calls through
  `providerPermissions` (they run in the worker thread).
- `serverWideRoots` still lists `workspace/` on the main thread when no `sessionRoots` are given
  (not the server's case: wiring passes them).

## Last verification
- tsc (apps/finisherd, src+test), check-file-size, check-agent-spawn (+ its node test),
  check-strip-types, check-module-escapes: pass. vitest agent-path-worker.test.ts 6/6 (4 runs,
  globalSetup cli-homes only).
