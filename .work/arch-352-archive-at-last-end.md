# arch-352-archive-at-last-end
Goal: #352 archive a fully merged root when its last writer session ends (arch D42).
Status: implemented (reviews/archive.ts, ReviewWorkflow.archiveFinished, ReviewLink.sessionEnded archive step), tests and spec notes in; awaiting review.
Next step: review the branch, then the full set and `pnpm e2e` before merging into sp4c-edit-breadth.
Blockers/questions: none. On landing: file gap C as a Gitea issue (openSession failure path / a crash between an end and its check skip the archive check).
Last verification: 2026-11-20 typecheck ok; vitest agent-cowriter-review, reviews-authors, agent-review-link, reviews-conflicts (92 passed, 3 runs), reviews-workflow, reviews-auto-merge, agent-auto-merge, agent-cowriter, agent-rollback, agent-outcomes, reviews-rederive (183 passed); check-file-size ok. Full set and e2e not run.
