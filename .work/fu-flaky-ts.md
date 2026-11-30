# fu-flaky-ts

## Goal
Make finisherd flakes #1003-#1007 and #1010 deterministic (owner decision 2026-11-30: no flaky tests).

## Status
- Pushed: #1010 (scanBudget seam, operation bounds), #1006 (FakeHost redispatch), #1003 (deadline sleeps), #1004/#1005 (test.checkpoint holdAt).
- 10-run loaded proofs (macOS host, at f4b85c0a4, beside 8 looping fin-store test binaries): 10/10 per file for #1003, #1004/#1005, #1006, #1010.
- #1007 open: 0.9 s alone at a 100 % CPU quota; suspect fsync-bound setup (create + 6 synchronous=FULL commits) under a loaded disk.

## Next step
- Review fixes: deadline sleep never ends early (B1); regen holdAt (B2); pause_all's plain job held (O1).
- Build; fin-workers family_test, host_common, host_unix (release); regen check, gates; one run of control and media-render-kind.
- #1007: time storage.test.ts in its file under CPU + fsync load; fix the cause.

## Blockers/questions
- Builds wait on the build host's heavy lock (land presubmits hold it for hours).

## Last verification
- Red at 100 % CPU quota + hogs (pre-fix): 0/3 for #1003, #1004, #1005, #1006 (3 tests), #1010 ms bound.
- macOS-host proof at f4b85c0a4: 10/10 per file for #1003, #1004/#1005, #1006, #1010 (the Rust tests were not run).
