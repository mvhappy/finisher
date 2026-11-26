# u2s3-t5-idle-release

## Goal
U2 stage 3 Task 5 (plan 2026-11-26-u2-stage3-branch-leases.md): idle release, the activity
signal, the release retry in the authority; post-write claim re-checks of step 5 tested.

## Status
Built; review fixes B1, O1, O2, O3 built and verified; pushed for re-review. Not merged into
integration (by request).

## Next step
Re-review, then merge into sp4c-edit-breadth. Tasks 5a/6 fence branch writes with
HeldLease::fence_write and hand the Activity at acquisition (plan Task 6 checklist).

## Blockers/questions
- None.

## Last verification
- Targeted fin-store suites (lease_idle + 14 lease/store suites), --lib lease::, new tests 20x,
  clippy -D warnings with and without test-hooks, cargo check xhost/fin-node/fin, pnpm gates.
