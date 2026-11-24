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
- see the final commit message / report.
