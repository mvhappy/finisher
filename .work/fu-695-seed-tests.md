# fu-695-seed-tests

Goal: #695 residuals of the seed supersede (#577), test-only.

Status:
- Hook name `compactSnapshotWrite` maps to `TickPoint::CompactSnapshotWrite` (fin-node test hooks, `engine.d.ts`); vitest checks the name is accepted and a near miss rejects `INVALID_OP`.
- Above-cap skip: not testable cheaply. `crate::scan::SNAPSHOT_CAP` is a plain 256 MiB const with no test hook or cfg value, and a snapshot is uncompressed JSON, so the skip needs a state whose JSON passes 256 MiB. Closed in the issue text, no fixture.

Next step: review, then merge into sp4c-edit-breadth.

Blockers/questions: none.

Last verification: see the commit message.
