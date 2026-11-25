# u2-stage2

Goal: U2 stage 2 (#215): per-branch logs, the orphan rule, subtree scope, branch authority, one format 4, privacy.
Plan: docs/superpowers/plans/2026-11-25-u2-stage2-branch-logs.md (Batch A = Tasks 0, 1 and the flip; B = 5-9 as amended; C = 10-11). Spec: sp4 §4.9 as amended 2026-11-25.

Status: Batch A done and reviewed. Batch B done; its review findings (items 1-8) fixed.
Next step: re-review of the Batch B fixes (focus: tail-as-transfer in chain/walk.rs, the authority rows in meta, the devices/ scan), then Task 10.
Blockers/questions:
- Owner decision pending: a server data copied from another server keeps the original id in `meta serverIds`, so `own_hashes` treats the original's segments as its own (import `exported`, origin local, compaction cleanup); this aligns import with rewind's rule. Should ids from a copy renewal (otherDirectory/otherMachine/sharedId) be excluded?
- Item 3: there is no in-memory branch index (the index is the `branches` table), so the authority state is kept as derived `meta` rows `authority:<branch>` beside it (no schema change); confirm with the plan owner.
- Coordinate Task 1's record fields and the seen-rev window change with lane C (model owner) before merging the stage.
- Task 10: old-format files are never restored (OLD_LAYOUT folders are read-only; restore.rs rebuilds via version_for_branch = 4/4): add tests for it, fix the stale comment at export/prepare.rs:148; split project_file.rs (535 lines) before adding to it.
- Not run: full pnpm test/gates, pnpm e2e, full finisherd/fin-node vitest.
- Base failures seen, not this branch's: fin-node history.test undo cases (#700), finisherd agent-subagents credential end (#713), plugins-hooks worker start (flaky).
Last verification: see the last fix commit (cargo test -p fin-core -p fin-store -p fin -p fin-store-xhost, clippy -D warnings, check-generated-types, contracts envelopes + finisherd engine-events vitest).
