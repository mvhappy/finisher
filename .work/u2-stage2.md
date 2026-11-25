# u2-stage2

Goal: U2 stage 2 (#215): per-branch logs, the orphan rule, subtree scope, branch authority, one format 4, privacy.
Plan: docs/superpowers/plans/2026-11-25-u2-stage2-branch-logs.md (Batch A = Tasks 0, 1 and the flip; B = 5-9 as amended; C = 10-11). Spec: sp4 §4.9 as amended 2026-11-25.

Status: Batch A done and reviewed. Batch B: Task 5 done (orphan rule replaces the cascade).
Next step: Task 6 (subtree scope for CHAIN_FORK and branch conflict copies, branches[].readOnly), then 7, 8, 9.
Blockers/questions:
- Coordinate Task 1's record fields and the seen-rev window change with lane C (model owner) before merging the stage.
- Task 10: old-format files are never restored (OLD_LAYOUT folders are read-only; restore.rs rebuilds via version_for_branch = 4/4): add tests for it, fix the stale comment at export/prepare.rs:148.
- Not run in the flip: full pnpm test/gates, pnpm e2e (scripts/e2e read revs dynamically; node --check only).
- Base failures seen, not this branch's: fin-node history.test undo cases (#700), finisherd agent-subagents credential end (#713), plugins-hooks worker start (flaky).
Last verification: Task 5 commit message (cargo test -p fin-core -p fin-store -p fin, clippy -D warnings, fmt).
