# fu-flaky-ts

## Goal
Make finisherd flakes #1003-#1007 and #1010 deterministic (owner decision 2026-11-30: no flaky tests).

## Status
- Pushed: #1010 (scanBudget seam, operation bounds), #1006 (FakeHost redispatch), #1003 (deadline sleeps), #1004/#1005 (test.checkpoint holdAt).
- 10-run proofs: lane b runs them on the Mac (orch c15925); none on worker1.
- #1007 open: 0.9 s alone at a 100 % CPU quota; suspect fsync-bound setup (create + 6 synchronous=FULL commits) under a loaded disk.

## Next step
- Regen core types for TestCheckpointParams.holdAt; commit.
- Rebuild fin-node build:test; one green run of control, redispatch, media-render-kind, codexo-5; finisherd typecheck; family_test.
- #1007: time storage.test.ts in its file under CPU + fsync load; fix the cause.

## Blockers/questions
- Builds wait on worker1's heavy lock (land presubmits hold it for hours).

## Last verification
- Red at 100 % CPU quota + hogs (pre-fix): 0/3 for #1003, #1004, #1005, #1006 (3 tests), #1010 ms bound.
- Post-fix: not run yet (lock).
