# u2-stage2

Goal: U2 stage 2 (#215): per-branch logs, the orphan rule, subtree scope, branch authority, one format 4, privacy.
Plan: docs/superpowers/plans/2026-11-25-u2-stage2-branch-logs.md (Tasks 0-11, batches A 0-4, B 5-9, C 10-11). Spec: sp4 §4.9 as amended 2026-11-25.

Status: Batch A in progress: Task 0 done (u2s1 fixture, 8300d9a7f).
Next step: Tasks 1-2 as one commit, then Tasks 3, 4.
Blockers/questions: coordinate Task 1's record fields and the seen-rev window change with lane C (model owner) before merging the stage.
Last verification: cargo test -p fin-store --test fixtures_u2s1 green (Task 0).
