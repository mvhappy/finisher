# fu-870-win-shortpath

## Goal
Land #870 (Windows media worker in the AppContainer cannot open its job's files; CI
`media_sandbox_windows` SHM_REFUSED) into sp4c-edit-breadth, close #870, clean up. Lane l3.

## Status
- Fix done and reviewed: fin-shm open/windows/{final_path,learned}.rs (DOS -> NT final path,
  drive letter learned from the job directory, system-directory witness), fin-library leaf NT
  fallback, test hooks. Codex reviews all resolved (last: 7badd350c, probe skips only on
  AlreadyExists).
- PR #2 (GitHub, orch's) windows-2025 on d4990bcc1: every #870 test green (orch 22082). Other
  red rows there are not #870's (orch routes them to b under #228).
- Land: try 2 (l3-land-870b, c3d49f58c) died 15:00 CET in rust tests: host OOM on t3code
  (kernel killed fin-probe worker_memory + a claude process; land-check SIGTERM), not #870.
  Try 3 refused at disk (removed l3-870 target dir). Try 4 OOM-killed like try 2: cause is
  fin-probe worker_memory tests running side by side under nextest (SERIAL mutex is in-process);
  fixed by a nextest test-group in .config/nextest.toml. Try 5 refused at disk; try 6
  timed out at 150m in vitest (rust tests green incl. worker_memory). Try 7 with
  LAND_CHECK_TIMEOUT=4h: unit l3-land-870g (log ~/.cache/l3-land-870g.log).
- Child threads: none running (the Codex review child finished). Filed #1111 (gc flake).

## Next step
1. Wait for l3-land-870g to end (`systemctl --user is-active l3-land-870g`); don't move the branch
   meanwhile. If red on a test
   outside this diff that passes alone: merge origin/sp4c-edit-breadth, resubmit
   (`land submit --lane l3 --task 870`, in a detached unit: it outlives a 30-min tool limit).
2. On "landed": `gt issue close 870` citing the merge commit; `lane-msg send orch ... --from l3`
   (orch closes PR #2 and deletes its GitHub branch); unwatch PR #2 if still watched.
3. Cleanup: drop this docs-only handoff commit (`git reset --hard c3d49f58c`; the merge deletes
   .work anyway), `wt-done <this worktree> --into origin/sp4c-edit-breadth`,
   final report to orch (merges, closed/new issues, open).

## Blockers/questions
- None. #1111 fix (signals instead of sleeps in the test) waits as a patch for its own branch.

## Last verification
- Merged head (pre-c3d49f58c integration merge, 7badd350c): `pnpm gates` 66/66 incl cargo deny;
  windows-gnu clippy fin-shm+fin-library --all-targets -D warnings clean; fin-errors raised 4/4.
- Land check of 00a85fa47: only red was agent-codex-probe real_binary... (fixed on integration
  by f, 7be6e0dbb; merged in c3d49f58c) + #1111 flaky (passed alone 5/5).
- p3b Windows 11 @d08b298ce/77e992991: anchor_windows 14/14, media_sandbox_windows 3/3,
  open_contained_windows 9/9 (case test skipped there).
