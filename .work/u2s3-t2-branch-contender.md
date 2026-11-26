# u2s3-t2-branch-contender

## Goal
U2 stage 3 Task 2 (plan `docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md`):
`LeaseScope::Branch` and the per-branch contender; `LeaseScope::Project` unchanged, store untouched.

## Status
Built and verified; pushed to `home`. Not merged into `sp4c-edit-breadth` (integration owner merges).

## Next step
Integration owner: review and merge; then Task 3 (beat and scheduler) on a new branch.

## Blockers/questions
None.

## Last verification
2026-11-26: `lease_branch` 17/17, `--lib lease::authority` 11/11, lease regression set (+`lease_torn`,
`lease_files`) green with `--features test-hooks`; clippy -D warnings with and without test-hooks;
`cargo check -p fin-store-xhost --all-targets`; `pnpm gates` all 57 passed.
