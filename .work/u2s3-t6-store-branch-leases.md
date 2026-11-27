# u2s3-t6-store-branch-leases

## Goal
U2 stage 3 Task 6 (plan `docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md`): the store holds a lease per branch, acquired on demand.

## Status
- Feature built; review findings fixed (round 1: 1–5, 7–11; finding 6 rejected: Task 7 makes the gate per branch).
- Round 2 fixed: B1 (a release keeps a branch's pending wait), O1, O3, B2 (compaction takes its leases at a run's start, binds nothing across grace), O2 noted in the plan.
- `tests/lease_store_branch.rs`: 34.

## Next step
- Coordinator: fin-node/finisherd TS suites; re-review round 2; re-merge integration; land.

## Blockers/questions
- `newer.rs` NEWER_FORMAT now uses kind `NotTaken`: tell Lane A at landing.
- `check-clippy-config` gate fails on integration (#549), not this branch's.

## Last verification
- See the latest `fix(store)` commit message.
