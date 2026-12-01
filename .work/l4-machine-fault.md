# l4-machine-fault
Goal: land-check.sh exits 75 (EX_TEMPFAIL) when the MACHINE is unfit (too little disk, a missing tool), so land-runner requeues instead of rejecting clean entries.
Status: scripts/land-check.sh (machine() helper; disk() and preflight() exit 75), land-check-rerun.test.mjs updated + disk test added. Runner side is in the dotfiles repo (branch land-machine-fault).
Next step: land submit --lane l4 --remote home --skip-check (verified; runner side merged in dotfiles).
Blockers/questions: none.
Last verification: full heavy pnpm gates 63/63; node --test scripts/**/*.test.mjs 1418 pass, 0 fail, 20 skipped; land-check-rerun 28/28.
