# u2s3-t3-beat-scheduler

## Goal
U2 stage 3 Task 3 (plan docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md): the beat and the scheduler thread per open project, beat.lock, SERVER_ID_SHARED by run, one self-fence deadline, the restart shortcut per branch after the copy-class renewal.

## Status
Implemented and tested; plan boxes ticked with built notes. Not merged (integration owner merges).

## Next step
Review, then merge into sp4c-edit-breadth; Task 4 (shared fence pass) builds on lease/scheduler.rs step 2.

## Blockers/questions
None.

## Last verification
lease_beat + lease_branch (20x, 0 failures), lease regression set + devices + lease_beat (382 passed), --lib lease::, clippy with/without test-hooks, fin-store-xhost check; pnpm gates (see commit).
