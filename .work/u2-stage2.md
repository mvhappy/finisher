# u2-stage2

Goal: U2 stage 2 (#215): per-branch logs, the orphan rule, subtree scope, branch authority, one format 4, privacy.
Plan: docs/superpowers/plans/2026-11-25-u2-stage2-branch-logs.md (Batch A = Tasks 0, 1 and the flip; B = 5-9 as amended; C = 10-11). Spec: sp4 §4.9 as amended 2026-11-25.

Status: Batch A done: Task 0, Task 1, the flip (branch/branchSet on the child's own log end to end, one commit).
Next step: fresh review of Batch A, then Task 5 (orphan rule replaces the cascade: generations, sessions).
Blockers/questions:
- Coordinate Task 1's record fields and the seen-rev window change with lane C (model owner) before merging the stage.
- Owner to confirm: a stale-epoch writer's late new branch whose fork point survives is now kept, not set aside (branch_collide late_branches_of_two_devices_never_collide).
- Review: in a three-way collision a holder whose unexported first record loses on import drops it as DIVERGED_TAIL; another holder in the same spot kept its own until it imported (followers converge; cause not traced).
- Not run in the flip: full pnpm test/gates (only the JS files that create branches: fin-node history, journal-sources, contracts, 39 finisherd files), pnpm e2e (scripts/e2e read revs dynamically; node --check only).
- Base failures seen, not the flip's: fin-node history.test undo cases (#700), finisherd agent-subagents credential end (#713), plugins-hooks worker start (flaky).
Last verification: see the flip's commit message (cargo test -p fin-core -p fin-store -p fin, clippy -D warnings, check-generated-types, fmt).
