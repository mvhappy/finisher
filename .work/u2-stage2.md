# u2-stage2

Goal: U2 stage 2 (#215): per-branch logs, the orphan rule, subtree scope, branch authority, one format 4, privacy.
Plan: docs/superpowers/plans/2026-11-25-u2-stage2-branch-logs.md (Batch A = Tasks 0, 1 and the flip; B = 5-9 as amended; C = 10-11). Spec: sp4 §4.9 as amended 2026-11-25.

Status: Batch A done and reviewed. Batch B: Task 5 (orphan rule), Task 6 (subtree scope), Task 7 (branch authority), Task 8 (privacy) done.
Next step: Task 9 (per-branch manual recovery text, orphan recovery and rebuild tests), then the Batch B review.
Blockers/questions:
- Coordinate Task 1's record fields and the seen-rev window change with lane C (model owner) before merging the stage.
- Task 10: old-format files are never restored (OLD_LAYOUT folders are read-only; restore.rs rebuilds via version_for_branch = 4/4): add tests for it, fix the stale comment at export/prepare.rs:148.
- Not run in the flip: full pnpm test/gates, pnpm e2e (scripts/e2e read revs dynamically; node --check only).
- Task 9: recover's manual CHAIN_FORK/CONFLICT_COPY text is still project-wide (it names the first scoped reason only): move only that branch's files.
- Task 7 gaps for the review: no test that a merge whose source turns TRANSFERRED stays; the local tail never competes as a transfer (a holder's unexported transfer loses as DIVERGED_TAIL to a folder sibling); branches.appender is derived from the log, not a column (m0013 stays version-only); project_file.rs not split yet (535 lines; Task 10 adds to it).
- Base failures seen, not this branch's: fin-node history.test undo cases (#700), finisherd agent-subagents credential end (#713), plugins-hooks worker start (flaky).
Last verification: Task 8 commit message (cargo test -p fin-core -p fin-store -p fin, clippy -D warnings, fmt).
