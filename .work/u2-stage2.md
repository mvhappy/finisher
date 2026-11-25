# u2-stage2

Goal: U2 stage 2 (#215): per-branch logs, the orphan rule, subtree scope, branch authority, one format 4, privacy.
Plan: docs/superpowers/plans/2026-11-25-u2-stage2-branch-logs.md (Batch A = Tasks 0, 1 and the flip; B = 5-9 as amended; C = 10-11). Spec: sp4 §4.9 as amended 2026-11-25.

Status: Batches A and B done (B's findings fixed). Batch C Task 10 done (project file 3/3, m0013 13/13, OLD_LAYOUT for project file 2, restore tests, verify of the authority rows, fin server reset-id).
Next step: Task 11 (props_replay/props_devices, spec as built, the full set on macOS), then a fresh review of Batch C.
Blockers/questions:
- Owner decision pending: a server data copied from another server keeps the original id in `meta serverIds`, so `own_hashes` treats the original's segments as its own (import `exported`, origin local, compaction cleanup); this aligns import with rewind's rule. Should ids from a copy renewal (otherDirectory/otherMachine/sharedId) be excluded?
- Coordinate Task 1's record fields and the seen-rev window change with lane C (model owner) before merging the stage.
- fin server reset-id: finisherd's checkMoved treats renewed "reset" like the other renewals (marks the environment moved when other ids ran it); confirm that is wanted.
- Not run: full pnpm test/gates, pnpm e2e, full finisherd/fin-node vitest.
- Base failures seen, not this branch's: fin-node history.test undo cases (#700), finisherd agent-subagents credential end (#713), plugins-hooks worker start (flaky).
Last verification: see the last fix commit (cargo test -p fin-core -p fin-store -p fin -p fin-store-xhost, clippy -D warnings, check-generated-types, contracts envelopes + finisherd engine-events vitest).
