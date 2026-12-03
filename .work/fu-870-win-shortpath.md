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
- 088ddc6cb: repro test `look_runs_in_the_media_container_when_temp_is_an_8dot3_alias` + fin-shm
  names the failing final-path query. Expected: FAIL on p3b.
- 206159770: harness takes temp in its long form (`long_temp`, as vitest's `longTmpdir`, #228).
- Asked p3b (lane-msg 21219) for runs A (088ddc6cb) and B (206159770).

## Next step
- Await p3b's results; if A's message lacks "its final path", revisit the root cause.
- Merge origin/sp4c-edit-breadth, `pnpm gates` on pc-worker (fresh clone, submodules).

## Blockers/questions
- none

## Last verification
- clippy windows-gnu fin-shm clean; fin-workers can't cross-build here (no mingw);
  fin-shm Linux tests 85 passed
