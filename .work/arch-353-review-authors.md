# arch-353-review-authors
Goal: #353 (reopen by the session's author), #354 (adopt pre-0003 items; document ended co-writers), #356 (rederive re-check).
Status: implemented test-first (workflow.ts `#reopens`/`request`/`#adopt`, store.ts `adopt`, plan.ts `forget`, rederive.ts re-read); spec notes sp5 §8.1/§8.2, sp7 §6.5.
Next step: review, then land into sp4c-edit-breadth; on landing file the follow-up issue (rederive's outer `catchDefect` answers `[]` after items were made) and `review.request {author}` for the owner if not filed yet.
Blockers/questions: none.
Last verification: 2026-11-20, vitest reviews-authors, reviews-rederive, reviews-workflow, reviews-store, reviews-auto-merge, agent-auto-merge, agent-cowriter-review, agent-review, agent-review-link, agent-review-server: 211 passed; finisherd typecheck clean; check-file-size ok.
