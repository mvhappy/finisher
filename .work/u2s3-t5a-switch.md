# u2s3-t5a-switch

## Goal
U2 stage 3 Task 5a (plan `docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md`): the store takes `main`'s lease through `leases/`; every reader of the old lease files moves with it.

## Status
- Implemented and verified; branch pushed to `home`, not merged into `sp4c-edit-breadth`.

## Next step
- Review, then merge into `sp4c-edit-breadth` (the integration branch).

## Blockers/questions
- Owner: the project lease's code (`Lease`, `Contender`, `lease.lock`, `same_host`) is kept, unused by the store (plan built notes); remove it here or in a later task?
- #629 for branch leases writes the release by path at the located folder, not through the handle (`openat`) as the project lease did.

## Last verification
- `cargo test -p fin-store --features test-hooks` (whole package), clippy `-D warnings` with/without `test-hooks`, `cargo check -p fin-node -p fin --all-targets`, `cargo build -p fin-store-xhost`, the 4 TS suites, `pnpm gates`: all green (2026-11-26).
