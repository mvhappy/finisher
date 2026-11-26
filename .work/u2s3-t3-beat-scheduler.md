# u2s3-t3-beat-scheduler

## Goal
U2 stage 3 Task 3 (plan docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md): the beat and the scheduler thread per open project, beat.lock, SERVER_ID_SHARED by run, one self-fence deadline, the restart shortcut per branch after the copy-class renewal.

## Status
Implemented; review findings A-D fixed (beat.lock one shared hold per run; let-go release in step 5; id-guard test; ServerIdentity private fields). E is by design. Not merged (integration owner merges).

## Next step
Re-review of the fixes, then merge into sp4c-edit-breadth; Task 4 (shared fence pass) builds on lease/scheduler/mod.rs step 2; Task 5 extends step 5 (lease/scheduler/let_go.rs).

## Blockers/questions
None.

## Last verification
Review-fix commit: lease regression set + devices + lease_beat (214 passed), --lib lease:: (24), --lib server_id (25), lease_beat+lease_branch 40x (0 failures), clippy with/without test-hooks, check fin-store-xhost/fin-node/fin; pnpm gates (see commit).
