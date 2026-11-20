# arch-355-review-generation
Goal: #355 review merges and rejections pin the source branch's generation (HISTORY_REWOUND → REVIEW_STALE {rewound}).
Status: implemented and green (fin-store ReviewHead.generation, MergeReq/DropReq sourceGeneration; finisherd merge, close {rejected} and decide drops pinned; spec notes).
Next step: review, then merge into sp4c-edit-breadth and close #355 citing the merge commit.
Blockers/questions: none.
Last verification: cargo test -p fin-store, clippy fin-store/fin-node, fmt, check-generated-types, finisherd typecheck, vitest reviews-* + engine-calls + agent-auto-merge, check-file-size, git diff --check: all pass.
