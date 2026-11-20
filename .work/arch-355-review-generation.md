# arch-355-review-generation
Goal: #355 review merges and rejections pin the source branch's generation (HISTORY_REWOUND → REVIEW_STALE {rewound}).
Status: implemented and green through re-review round 3 (cancellation audit rows written per committed drop record; ownership recording best effort with a stderr warning).
Next step: re-review, then merge into sp4c-edit-breadth and close #355 citing the merge commit; #375 (one transaction for all drop records) stays open.
Blockers/questions: none.
Last verification: round 3 (after the integration merge): core-types generate + check-generated-types (no drift), fin-node build and build:test, finisherd typecheck, vitest reviews-rewound-chunks, reviews-rewound, reviews-authors, reviews-workflow, reviews-store, reviews-auto-merge, reviews-conflicts, reviews-rederive, reviews-verdicts (177 passed), check-file-size, check-strip-types, git diff --check: all pass.
