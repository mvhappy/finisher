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
- Land: try 7 presubmit green (6h50m, mostly heavy-slot wait) but the queue rejected it for
  conflicts; merged origin/sp4c-edit-breadth (nextest.toml: took f's groups; fin-shm
  open/windows.rs: import union). Also fixed the server-ready eval flake (orch OK, no issue).
  Try 8 green but rejected (fin-workers/Cargo.toml conflict: union of test-hooks features).
  Try 9: unit l3-land-870i (log ~/.cache/l3-land-870i.log), LAND_CHECK_TIMEOUT=4h.
- Child threads: none running (the Codex review child finished). Filed #1111 (gc flake).

## Next step
1. Wait for l3-land-870i to end (`systemctl --user is-active l3-land-870i`); don't move the branch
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
- Merge 3804c5799: windows-gnu clippy -D warnings fin-shm + fin-library --all-targets clean;
  linux clippy fin-shm clean; fin-shm lib 14/14. fin-workers windows-gnu clippy can't run on
  t3code (no mingw gcc); its merged test diff is comment-only.
- server-ready.test.ts: 10/10; with a 400 ms fake poll old fails, fixed passes.
- Try 7 land-check green at f1f2185b2 (pre-merge).
- Cleanup also: rm -rf ~/.cache/fin-targets/lane-l3.
