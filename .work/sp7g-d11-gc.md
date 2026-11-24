# sp7g-d11-gc: plan 7G Task 11 (fin workspace ls|gc and the console's gc)

## Goal
`workspace.list|gc` (server, fin, console); gc lists, a person approves the list, the server deletes
exactly it handle-relative under the workspace lock; #502's three gc bullets covered.

## Status
- Implemented with tests; mutants recorded in the plan's Task 11 *As built* note.

## Next step
- Review, then merge into sp4c-edit-breadth; run `rtk pnpm e2e` there.

## Blockers/questions
- Design lines under Task 11 (list on the card via payload, `ended` final, ages, in-memory lists) for a judge.
- Windows `gc_reparse_point_not_followed` not run (compile-checked only, windows-gnu target).
- #502 notes left: lock held through a 2 GiB stage; library file hydrated before its size check.

## Last verification
- 2026-11-24: cargo test fin-probe 128, fin-node 318, fin-core 1414, fin 747+ (FIN_REQUIRE_SERVER=1;
  only failure cli_jobs_online server_status_reports_job_caps: env, sandboxed=true here, untouched code);
  vitest 20 files 393 tests; tsc contracts/fin-node/finisherd; clippy -D warnings clean (fin, fin-node with
  --features fin-store/test-hooks: fin-store lease/record.rs unused `path` is pre-existing); fmt ok;
  gates 53/54: the disallowed_methods clippy fails on pre-existing fin-workers test compile errors.
