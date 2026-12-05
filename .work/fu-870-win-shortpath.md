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
- Land: try 9 green, then the runner rejected it (plugin conformance, fin-plugin-test --lib;
  not reproducible on t3code: 78/78 x3 + the exact 4-package command x2). Merged integration
  (bb3df89e6), quarantined threads reader_never_waits_for_writer (#1245, mine, fix <48 h).
  Try 10 green, rejected (flaky-quarantine.json conflict, union). Try 11: unit l3-land-870k
  (log ~/.cache/l3-land-870k.log), LAND_CHECK_TIMEOUT=4h.
- Child threads: none running (the Codex review child finished). Filed #1111 (gc flake).

## Next step
1. Wait for l3-land-870k to end (`systemctl --user is-active l3-land-870k`); don't move the branch
   meanwhile. If red on a test outside this diff that passes alone: merge origin/sp4c-edit-breadth, resubmit
   (`land submit --lane l3 --task 870`, in a detached unit: it outlives a 30-min tool limit).
2. On "landed": `gt issue close 870` citing the merge commit; `lane-msg send orch ... --from l3`
   (orch closes PR #2 and deletes its GitHub branch); unwatch PR #2 if still watched.
3. Cleanup: `wt-done <this worktree> --into origin/sp4c-edit-breadth`; rm -rf
   ~/.cache/fin-targets/lane-l3 and the scratch worktree ~/.cache/l3-pt-wt; report to orch.
4. Then fix #1245 (threads test, signal not wall clock) on its own branch; drop its quarantine.

## Blockers/questions
- None.

## Last verification
- Merge 3804c5799: windows-gnu clippy -D warnings fin-shm + fin-library --all-targets clean;
  linux clippy fin-shm clean; fin-shm lib 14/14. fin-workers windows-gnu clippy can't run on
  t3code (no mingw gcc); its merged test diff is comment-only.
- server-ready.test.ts: 10/10; with a 400 ms fake poll old fails, fixed passes.
- Cleanup also: rm -rf ~/.cache/fin-targets/lane-l3.
