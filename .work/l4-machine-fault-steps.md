# l4-machine-fault-steps
Goal: a STEP's own machine fault (build-skew-next's SKEW_NEXT_DISK) exits 75 and land-check.sh exits 75 when every failed step did, so the runner requeues instead of rejecting.
Status: build-skew-next.mjs (MachineFault, exit 75), land-client-gates.mjs (child 75 / freeDisk / tools: exit 75, was 2), land-check.sh (failed_rc, no rerun of a 75 step, summary line) and tests done.
Next step: queue right behind l4-machine-fault (land submit).
Blockers/questions: none.
Last verification: node tests of the three touched files pass; full gates pending.
