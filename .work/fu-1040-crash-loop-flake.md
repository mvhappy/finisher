# fu-1040-crash-loop-flake
Goal: fix flaky `library_loop_leaves_system_jobs_running` (#1040): the test checked the library's process on a 2 s poll after the loop mark, but the stop runs after the mark.
Status: test fix written (loop/exit waits use `until` + `processGone`); UNVERIFIED (heavy queue wait, nothing run yet).
Next step: scratch repro in archive/repro-1040 (old vs new, 3x each, stop delayed 3 s); 10x file run with FIN_STRICT_TIMING=1; finisherd typecheck; `node scripts/gates.mjs`; comment on #1040.
Blockers/questions: none.
Last verification: none yet.
