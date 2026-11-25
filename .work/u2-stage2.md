# u2-stage2

Goal: U2 stage 2 (#215): per-branch logs, the orphan rule, subtree scope, branch authority, one format 4, privacy.
Plan: docs/superpowers/plans/2026-11-25-u2-stage2-branch-logs.md (Tasks 0-11, batches A 0-4, B 5-9, C 10-11). Spec: sp4 §4.9 as amended 2026-11-25.

Status: Batch A stopped after Task 1. Done: Task 0 (u2s1 fixture), Task 1 (fin-core format 4 fields, shape-told fold; committed alone, green).
Next step: owner/controller decides how to re-cut Batch A (see Blockers), then Task 2.
Blockers/questions:
- Plan defect: Task 2 cannot land green alone. Moving create/branchSet to the child's log makes 139 fin-store tests in 29 binaries fail (measured): followers never learn a child (import classifies by the parent's record: Task 4), derived::compute/verify read branch records only from parents' logs (Task 9), collisions/cascade/recover/rebuild/compaction assume parent-log records (Tasks 5, 9), many values move (main's head after branch new). Needs a re-cut: e.g. Tasks 2+4 plus the derived/verify part of Task 9 and the Decision 33 part of Task 5 in one commit, with the re-blesses.
- Task 2 work in progress (create/branchSet on own log, staged child row, partial exemption, sourceAt, segment 4/4 and decode checks) is saved as archive/u2-stage2/task2-wip.patch in the implementing worktree only (git-ignored; reapply with git apply).
- Coordinate Task 1's record fields and the seen-rev window change with lane C (model owner) before merging the stage.
Last verification: cargo test -p fin-core -p fin-store green at 969ee5119 (format_v3 re-run after its re-bless); clippy -p fin-core -p fin-store -p fin --all-targets clean; check-generated-types ok.
