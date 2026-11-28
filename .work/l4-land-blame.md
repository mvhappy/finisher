# l4-land-blame

Goal: blame by plan for the merge queue: land-check writes a failure summary (LAND_FAILURES_OUT),
land-plan --json names packageDirs/vitestDirs, land-blame.mjs names a red batch's suspects.

Status: done, review findings fixed; home/l4-land-check-nextest merged in; not submitted to the queue.

Next step: owner review; land after l4-land-check-nextest. The runner side is the dotfiles branch
land-runner-blame (deploy after both land).

Blockers/questions: none.

Last verification: node --test scripts/land-*.test.mjs (95 pass); shellcheck scripts/land-check.sh;
node scripts/check-file-size.mjs; node scripts/check-commit-messages.mjs.
