# fu-1027-qos-promote-flake

Goal: #1027 — qos-promote tests hold `test.qos`/`test.helper` on a test-controlled gate (`releaseFile`), no run time as a window.

Status: done, merged with integration, verified; awaiting lane C to land (not submitted).

Next step: lane C lands it; close #1027 citing the merge commit.

Blockers/questions: none.

Last verification: repro old 0/3 pass (2 fails each), new 3/3 (9/9); FIN_STRICT_TIMING=1 file 10/10; finisherd typecheck ok; gates 63/63.
