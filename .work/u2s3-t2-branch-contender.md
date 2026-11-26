# u2s3-t2-branch-contender

## Goal
U2 stage 3 Task 2 (plan `docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md`):
`LeaseScope::Branch` and the per-branch contender; `LeaseScope::Project` unchanged, store untouched.

## Status
Built; review findings B1, O1–O3 fixed (plus a temp-sweep race between branches); pushed to `home`. Not merged into `sp4c-edit-breadth` (integration owner merges).

## Next step
Integration owner: review and merge; then Task 3 (beat and scheduler) on a new branch.

## Blockers/questions
None.

## Last verification
2026-11-26: `lease_branch` 25/25 (+`lease_torn`, `lease_files`, `folder_io_gate`), `--lib lease::` 24/24,
lease regression set 266 passed with `--features test-hooks`; clippy -D warnings with and without
test-hooks; `cargo check -p fin-store-xhost --all-targets`; `pnpm gates`.
