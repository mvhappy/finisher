# u2-stage2

Goal: U2 stage 2 (#215): per-branch logs, the orphan rule, subtree scope, branch authority, one format 4, privacy.
Plan: docs/superpowers/plans/2026-11-25-u2-stage2-branch-logs.md (Batch A = Tasks 0, 1 and the flip; B = 5-9 as amended; C = 10-11). Spec: sp4 §4.9 as amended 2026-11-25.

Status: Batch A done and reviewed. Batch B done: Tasks 5-9, one commit each.
Next step: fresh review of Batch B (focus: the arrival-order tests, transfers in chain/walk.rs, the deferred lease reason in write.rs), then Task 10.
Blockers/questions:
- Coordinate Task 1's record fields and the seen-rev window change with lane C (model owner) before merging the stage.
- Task 10: old-format files are never restored (OLD_LAYOUT folders are read-only; restore.rs rebuilds via version_for_branch = 4/4): add tests for it, fix the stale comment at export/prepare.rs:148; split project_file.rs (535 lines) before adding to it.
- Review: no test that a merge whose source turns TRANSFERRED stays; a holder's unexported transfer loses as DIVERGED_TAIL to a folder sibling (the local tail never competes as a transfer); branches.appender is derived from the log, not a column (m0013 stays version-only).
- Review: a DB copied from another server (meta serverIds) now counts that server's segments as its own (import.rs re-blesses in Task 8).
- Not run in Batch B: full pnpm test/gates, pnpm e2e, finisherd/fin-node vitest (no TS source touched; contracts vitest ran).
- Base failures seen, not this branch's: fin-node history.test undo cases (#700), finisherd agent-subagents credential end (#713), plugins-hooks worker start (flaky).
Last verification: Task 9 commit message (cargo test -p fin-core -p fin-store -p fin, clippy -D warnings, fmt, check-generated-types).
