# sp7g-d11-gc: plan 7G Task 11 (fin workspace ls|gc and the console's gc)

## Goal
`workspace.list|gc` (server, fin, console); gc lists, a person approves the list, the server deletes
exactly it handle-relative under the workspace lock; #502's three gc bullets covered.

## Status
- Implemented; design-judge/reviewer findings 1-12, 14, 15 fixed with tests (plan Task 11 notes).

## Next step
- Re-review, then merge into sp4c-edit-breadth; run `rtk pnpm e2e` there.

## Blockers/questions
- Design lines under Task 11 for a judge (list on the card via payload, `ended` final, no lock in resume,
  person's gc only lists, ages, in-memory per-project lists, existence check scope).
- Review 13 deferred: handle-relative scan (listing walks by path with lstat).
- Windows `gc_reparse_point_not_followed` not run (compile-checked only, windows-gnu target).
- #502 notes left: lock held through a 2 GiB stage; library file hydrated before its size check.

## Last verification
- 2026-11-24 after merging sp4c-edit-breadth (0dddd920d): fin-probe 131, fin-node 319, fin-core 1414,
  fin 751 (FIN_REQUIRE_SERVER=1; rpc_contract captured_frames_replay fails: integration's CONFLICT
  frame gained details.since, untouched here); vitest 19 files 371; tsc x3; fmt ok; gates 54/55
  (disallowed_methods: pre-existing fin-workers test errors); clippy fin with fin-store/test-hooks
  fails on integration's unused exit constants in crates/fin/src/output.rs (unchanged from integration).
