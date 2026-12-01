# fu-1040-crash-loop-flake
Goal: fix flaky `library_loop_leaves_system_jobs_running` (#1040): the test checked the library's process on a 2 s poll after the loop mark, but the stop runs after the mark (grace 2 s, then a kill).
Status: fixed and verified after the review (processGone strict, strict-mode bounds); ready for lane C to submit.
Next step: land (lane C); close #1040 citing the merge commit.
Blockers/questions: none.
Last verification: repro old 3/3 fail, new 3/3 pass (stop delayed 3 s); file 10x FIN_STRICT_TIMING=1 28/28 each; process-gone unit test and 4 callers' files 38/38; finisherd typecheck clean; check-test-waits clean; gates 63/63.
