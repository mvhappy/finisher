# u2s3-t6-store-branch-leases

## Goal
U2 stage 3 Task 6 (plan `docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md`): the store holds a lease per branch, acquired on demand.

## Status
- Feature built; review findings fixed (round 1: 1–5, 7–11; finding 6 rejected: Task 7 makes the gate per branch).
- Round 2 fixed: B1, O1, O3, B2, O2 noted in the plan.
- Round 3 fixed: K1 (no `main` for a step that cannot run; holds are no activity), O-a, O-b, O-c, O-d (pending gate wired).
- Tests: `tests/lease_store_branch.rs` 34, `tests/lease_store_branch_compact.rs` 6.

## Next step
- Coordinator: fin-node/finisherd TS suites; re-review round 3; re-merge integration; land.

## Blockers/questions
- `newer.rs` NEWER_FORMAT now uses kind `NotTaken`: tell Lane A at landing.
- `check-clippy-config` gate fails on integration (#549), not this branch's.

## Last verification
- See the latest `fix(store)` commit message.
