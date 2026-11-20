# arch-355-review-generation
Goal: #355 review merges and rejections pin the source branch's generation (HISTORY_REWOUND → REVIEW_STALE {rewound}).
Status: implemented and green, review round 2 fixed (a refused later drop record keeps the earlier ones, recorded as the review's own; fresh generation pinned, tested).
Next step: re-review, then merge into sp4c-edit-breadth and close #355 citing the merge commit; #375 (one transaction for all drop records) stays open.
Blockers/questions: none.
Last verification: round 2: finisherd typecheck, vitest reviews-rewound-chunks, reviews-rewound, reviews-authors, reviews-workflow, reviews-auto-merge, reviews-conflicts, reviews-store, reviews-rederive, reviews-verdicts, check-file-size, git diff --check: all pass. Round 1 cargo checks unchanged (no Rust touched).
