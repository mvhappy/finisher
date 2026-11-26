# u2s3-t6-store-branch-leases

## Goal
U2 stage 3 Task 6 (plan `docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md`): the store holds a lease per branch, acquired on demand.

## Status
- `refactor:` split of `write.rs` (refusals to `write/refuse.rs`) committed.
- Feature built: `StoreLeases`, per-branch lease control (`tick/leases.rs`), write rounds (`write/leases.rs`), per-branch export/compaction fences, restart shortcut at open, `main`'s holder observed for status.
- New suite `tests/lease_store_branch.rs` (14) green; regression suites moved to on-demand acquisition.

## Next step
- Fix the Opus review's blockers (review running); clippy + gates; re-merge integration; land.

## Blockers/questions
- `newer.rs` NEWER_FORMAT now uses kind `NotTaken`: tell Lane A at landing.

## Last verification
- After merging integration (13a, privacy scan): fin-store (test-hooks, --no-fail-fast) 1443 passed, 0 failed.
