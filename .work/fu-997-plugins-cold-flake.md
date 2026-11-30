# fu-997-plugins-cold-flake

## Goal
Fix the flaky `plugins-cold` > `cold_job_never_warm` (#997) at its cause.

## Status
- Cause: the job host reaps a group's leader only once the group is released (`closeGroup`,
  after the attempt's end; `fin-jobhost` `reap_leader`), so a job can be done while its exited
  worker is still a zombie; the test's `gone()` (`kill(pid, 0)`) counted a zombie as alive.
- Fix: `gone()` in `test/support/plugin-cold-rig.ts` asks whether the process exited (no entry,
  or a zombie); no production change, every assertion kept.
- Repro (scratch, untracked): delaying `EngineHost.closeGroup` by 1 s fails 1/1 before
  (both probes `state=Z`, parent the test process).

## Next step
- Lane c runs the proofs on another host: repro before/after, the file 10x with
  FIN_STRICT_TIMING=1, 10 full `apps/finisherd` runs (`--maxWorkers=3`); then comment on #997.

## Blockers/questions
- None.

## Last verification
- Repro before the fix: 1/1 failed on `gone()`. Alone, the file 40/40 under 6 CPU burners (no fail before the fix).
