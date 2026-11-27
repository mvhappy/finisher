# u2s3-t6-store-branch-leases

## Goal
U2 stage 3 Task 6 (plan `docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md`): the store holds a lease per branch, acquired on demand.

## Status
- Feature built; the Opus review's findings 1–5 and 7–11 fixed (finding 6 rejected: Task 7 makes the gate per branch).
- `tests/lease_store_branch.rs`: 29 (15 from the review fixes).

## Next step
- Re-review the fixes; re-merge integration; land.

## Blockers/questions
- `newer.rs` NEWER_FORMAT now uses kind `NotTaken`: tell Lane A at landing.
- `check-clippy-config` gate fails on integration (#549), not this branch's.

## Last verification
- See the latest `fix(store)` commit message.
