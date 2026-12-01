# l4-machine-fault
Goal: land-check.sh exits 75 (EX_TEMPFAIL) when the MACHINE is unfit (too little disk, a missing tool), so land-runner requeues instead of rejecting clean entries.
Status: scripts/land-check.sh (machine() helper; disk() and preflight() exit 75), land-check-rerun.test.mjs updated + disk test added. Runner side is in the dotfiles repo (branch land-machine-fault).
Next step: full gates + script tests on the merge with home/sp4c-edit-breadth, then land submit --lane l4 --remote home --skip-check.
Blockers/questions: none.
Last verification: node --test scripts/land-check-rerun.test.mjs 28/28 (before the gates run).
