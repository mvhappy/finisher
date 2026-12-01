# fu-1028-analysis-priority-flake

Goal: #1028 — analysis-stage tests hold the caught analysis on a test-released gate, not a timed sleep.

Status: done, merged with integration, verified; awaiting lane C to land (not submitted).

Next step: lane C lands it; close #1028 citing the merge commit.

Blockers/questions: none.

Last verification: repro old 0/3 pass (3 fails each), new 3/3; FIN_STRICT_TIMING=1 file 10/10 (30/30); finisherd typecheck ok; gates 63/63 (incl. check-test-waits).
