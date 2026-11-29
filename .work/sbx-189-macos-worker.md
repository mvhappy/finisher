# sbx-189-macos-worker

## Goal
#189: the macOS `worker` row of `READY`, with per-job grants and Metal's shader caches (owner option b).

## Status
- Done and pushed: VT/AudioToolbox, IOSurface, helper literals, per-job grants, `WorkerInput.gpu_caches` (dirhelper + user cache dir), `READY` row, spec evidence, #876 (plan Task 21, read-only archive).
- Not submitted: lands after `sbx-189-macos-agent` (queued); coordinator gives the go.

## Next step
- When the agent branch lands: merge `home/sp4c-edit-breadth`, `pnpm regen --merge` on conflicts, rerun fin-sandbox, clippy, touched suites, gates; submit on the coordinator's go.

## Blockers/questions
- None.

## Last verification (2026-11-29, macOS 27, M4)
- Metal cold look confined 103/149 ms vs unconfined 88/169 ms; preview e2e passes.
- #810 warm scrub p95 102.8 / 97.1 / 112.8 ms (budget 120 ms).
