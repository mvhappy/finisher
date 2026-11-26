# u2s3-t5a-switch

## Goal
U2 stage 3 Task 5a (plan `docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md`): the store takes `main`'s lease through `leases/`; every reader of the old lease files moves with it.

## Status
- Implemented; review findings fixed (B1 #629 through the handle, B2 unexported rows at rest, the project lease removed, xhost check stall, doc pointers, Task 13 note); final review's optional O1–O6 fixed (claims listed through the `leases/` handle on Unix; the link and swap-race repros kept as tests); pushed to `home`, not merged into `sp4c-edit-breadth`.

## Next step
- Merge into `sp4c-edit-breadth` (the integration branch).

## Blockers/questions
- None.

## Last verification
- 2026-11-26 (O1–O6): fin-store `--lib` and the lease_branch*/lease_switch/lease_fence_pass/lease_idle/folder_io_gate suites (test-hooks), new tests 10×, clippy `-D warnings` with/without `test-hooks`, `cargo check -p fin-store-xhost -p fin-node -p fin --all-targets`, `pnpm gates`. Earlier: whole fin-store package, the 4 TS suites.
