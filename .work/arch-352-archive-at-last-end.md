# arch-352-archive-at-last-end
Goal: #352 archive a fully merged root when its last writer session ends (arch D42).
Status: round-2 redesign in (fin-store BranchSet.expect_head, reviews/marks.ts shared/exclusive mark, no compensation); awaiting re-review.
Next step: re-review, then the full set and `pnpm e2e` before merging into sp4c-edit-breadth.
Blockers/questions: none. Gap C and the in-flight-request residual are issue #367.
Last verification: 2026-11-20 cargo test -p fin-store --test branches (27 ok); clippy fin-store+fin-node -D warnings clean; cargo fmt --check clean; fin-node napi rebuilt; finisherd typecheck ok; check-file-size ok; git diff --check ok; vitest agent-cowriter-review, reviews-authors, agent-review-link, reviews-conflicts, reviews-rederive (114 passed, 2 runs), reviews-workflow, reviews-auto-merge, agent-auto-merge, agent-cowriter, agent-rollback, agent-outcomes, reviews-store, history (173 passed). Full set and e2e not run.
