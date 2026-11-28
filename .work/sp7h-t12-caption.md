# sp7h-t12-caption

Goal: plan 7H Task 12 (#830): build `caption-too-long` with seeded task fonts; `ami-one-speaker` needs `speakerLabels`.

Status: review findings B1, S1, S2, O1-O4 fixed; re-verification in progress.

Next step: reviewer lands it (merge deletes this file); then close #830 citing the merge commit.

Blockers/questions: none.

Last verification: `pnpm eval check` 9 ok, 1 skipped (`ami-one-speaker`, needs speakerLabels), after the B1 fix.
