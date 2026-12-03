# fu-870-win-shortpath

## Goal
Windows CI `media_sandbox_windows::look_and_thumbs_…` green (#870): `SHM_REFUSED` on the job
dir when `TEMP` is the 8.3 `C:\Users\RUNNER~1\…`.

## Status
- Root cause (inferred, to confirm on p3b): the test harness hands the contained worker 8.3
  paths; `fin-shm` `anchor::record` opens the job dir fine but `GetFinalPathNameByHandleW`
  (normalised) must expand `RUNNER~1`, which needs a listing the container lacks. On the same
  CI run `host_sandbox_windows` opened `RUNNER~1\…` files in a container with plain `std::fs`.
  finisherd already hands long paths (`canonicalServerData`, `real-path.ts`).
- Commit 1: repro test `look_runs_in_the_media_container_when_temp_is_an_8dot3_alias` + fin-shm
  names the failing final-path query. Expected: FAIL on p3b.
- Commit 2 (todo): harness takes temp in its long form (as vitest's `longTmpdir`, #228).

## Next step
- p3b run at commit 1 (expect FAIL), then at commit 2 (expect green).
- Merge origin/sp4c-edit-breadth, `pnpm gates` on pc-worker (fresh clone, submodules).

## Blockers/questions
- none

## Last verification
- (pending) clippy x86_64-pc-windows-gnu fin-shm fin-workers
