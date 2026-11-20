# arch-352-archive-at-last-end
Goal: #352 archive a fully merged root when its last writer session ends (arch D42).
Status: implemented; review blockers B1/B2 fixed (post-write check, `<sessionId>.end.unarchive` compensation); awaiting re-review.
Next step: re-review, then the full set and `pnpm e2e` before merging into sp4c-edit-breadth.
Blockers/questions: none. Gap C is issue #367 (cited in the sub-project 5 §8.2 note).
Last verification: 2026-11-20 typecheck ok; check-file-size ok; git diff --check ok; vitest agent-cowriter-review, reviews-authors, agent-review-link, reviews-conflicts (98 passed, 2 runs), reviews-workflow, reviews-auto-merge, agent-auto-merge, agent-cowriter, agent-rollback, agent-outcomes, reviews-rederive (156 passed). Full set and e2e not run.
