# u2s3-t6-store-branch-leases

## Goal
U2 stage 3 Task 6 (plan `docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md`): the store holds a lease per branch, acquired on demand.

## Status
- `refactor:` split of `write.rs` (refusals to `write/refuse.rs`) committed.
- Feature built: `StoreLeases`, per-branch lease control (`tick/leases.rs`), write rounds (`write/leases.rs`), per-branch export/compaction fences, restart shortcut at open, `main`'s holder observed for status.
- New suite `tests/lease_store_branch.rs` (14) green; regression suites moved to on-demand acquisition.

## Next step
- Review of Task 6 (coordinator); then Task 7.

## Blockers/questions
- `tests/fixtures_u2s2.rs` asserts the open takes the released lease: owned by Lane A (Task 13a turns it into `OLD_LAYOUT`).
- `newer.rs` touched (drop-all line and its lost kind): coordinate with Lane A.

## Last verification
- fin-store (test-hooks): 1437 passed, 1 failed (`fixtures_u2s2`, Lane A). Clippy clean with/without test-hooks; xhost/fin-node/fin check clean; 4 TS suites 95/95.
