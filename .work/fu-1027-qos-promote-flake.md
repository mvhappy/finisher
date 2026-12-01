# fu-1027-qos-promote-flake

Goal: #1027 — qos-promote tests hold `test.qos`/`test.helper` on a test-controlled gate (`releaseFile`), no run time as a window.

Status:
- Gate added (fin-jobs params, fin-workers `released`/`wait_released`); tests use `release`/`raised`.
- Second cause found by the FIN_STRICT_TIMING 10x run (0/10): a resumed run spawned at utility never gets `promote` (Linux reports `default`), so it waited the full 15 s `waitMs`. Fixed: a released gate ends the promote-wait; `test.qos` sends progress 1 once raised, and the join/engine-promote tests wait for it before releasing.
- Generated schema/index not yet regenerated for the last doc-comment change.

Next step: under heavy: `pnpm regen`, fin-node `build:test`, repro 3x old/new (archive), file 10x FIN_STRICT_TIMING=1, finisherd typecheck, `node scripts/gates.mjs`; amend nothing, add a commit; comment on #1027.

Blockers/questions: worker2 heavy lock held by other lanes' land-check/verify jobs; the rebuild waited 2 h and was stopped.

Last verification: first version (gate only): repro old 0/3 pass, new 3/3 pass (9/9); strict 10x 0/10 (resume test 15 s) -> fixed in code, not yet re-run.
