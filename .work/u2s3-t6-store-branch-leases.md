# u2s3-t6-store-branch-leases

## Goal
U2 stage 3 Task 6 (plan `docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md`): the store holds a lease per branch, acquired on demand.

## Status
- Feature built; review rounds 1–3 fixed (round 1 finding 6 rejected: Task 7 makes the gate per branch).
- Round 4 fixed: B1 (waiting phase 2 parked), O1–O3, O5; O4 noted in the plan; `reserved_links` close race fixed.
- Tests: `tests/lease_store_branch.rs` 34, `tests/lease_store_branch_compact.rs` 7, `compact/taken_tests.rs` 3.

## Next step
- Coordinator: fin-node/finisherd TS suites and gates; re-review round 4; re-merge integration; land.

## Blockers/questions
- `newer.rs` NEWER_FORMAT now uses kind `NotTaken`: tell Lane A at landing.
- `check-clippy-config` gate fails on integration (#549), not this branch's.
- Kept orphan packs are still re-looked at every 60 s with leases (`cleanup::keep_until`): not measured; review whether it churns like B1 did.

## Last verification
- See the latest `fix(store)` commit message.
