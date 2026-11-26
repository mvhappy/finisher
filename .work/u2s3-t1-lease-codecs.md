# u2s3-t1-lease-codecs

## Goal
U2 stage 3 Task 1 (plan `docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md`): `leases/` names, record v4, beat v1, per-branch claim names, device-hash ids. Nothing writes `leases/` yet.

## Status
- Built and committed: `lease/names.rs`, `lease/beat.rs`, record v4 in `lease/record.rs`, `Claims` scope in `lease/claim.rs`, `tests/lease_files.rs`.
- Not merged into `sp4c-edit-breadth` (integration owner merges).

## Next step
- Review, then merge into integration; Task 2 starts from it.

## Blockers/questions
- None.

## Last verification
- `cargo test -p fin-store --test lease_files`, `--lib lease::`, the lease regression set (plus `lease_torn`): green.
- `cargo check -p fin-store-xhost --all-targets`; clippy `-p fin-store --all-targets -D warnings` with and without `test-hooks`: clean.
- `pnpm gates`: 56 of 57 pass; only `check-worker-spawn` (#364, pre-existing, `fin-workers/src/test_alone.rs`).
