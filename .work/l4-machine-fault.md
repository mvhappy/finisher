# l4-machine-fault
Goal: land-check.sh exits 75 (EX_TEMPFAIL) when the MACHINE is unfit (too little disk, a missing tool), so land-runner requeues instead of rejecting clean entries.
Status: scripts/land-check.sh (machine() helper; disk() and preflight() exit 75), land-check-rerun.test.mjs updated + disk test added. Runner side is in the dotfiles repo (branch land-machine-fault).
Next step: land submit --lane l4 --remote home --skip-check (verified; runner side merged in dotfiles).
Blockers/questions: none.
Last verification: full heavy pnpm gates 63/63 + node script tests 1418 pass on 633b47a51 (before merging the newer sp4c-edit-breadth); after the merge: land-check/presubmit/plan/blame tests 97/97.
