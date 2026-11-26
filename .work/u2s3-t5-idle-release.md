# u2s3-t5-idle-release

## Goal
U2 stage 3 Task 5 (plan 2026-11-26-u2-stage3-branch-leases.md): idle release, the activity
signal, the release retry in the authority; post-write claim re-checks of step 5 tested.

## Status
Built and verified; pushed for review. Not merged into integration (by request).

## Next step
Review, then merge into sp4c-edit-breadth. Task 5a wires the store's per-branch Activity
(writes in flight before the fence, unexported rows) when the store takes main via leases/.

## Blockers/questions
- None.

## Last verification
- Targeted fin-store suites (lease_idle + 14 lease/store suites), --lib lease::, lease_idle 20x,
  clippy -D warnings with and without test-hooks, cargo check xhost/fin-node/fin, pnpm gates.
