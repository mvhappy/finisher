# arch-353-review-authors
Goal: #353 (reopen by the session's author), #354 (adopt pre-0003 items; document ended co-writers), #356 (rederive re-check).
Status: implemented; review blockers B1-B3 fixed (atomic adoption after the plan in `adopt.ts`, per-item `hold` in the workflow, plan cache keyed by author, author re-check before merge/close writes); spec notes sp5 §8.1/§8.2, sp7 §6.5.
Next step: re-review, then land into sp4c-edit-breadth; on landing file the follow-up issue (rederive's outer `catchDefect` answers `[]` after items were made) and `review.request {author}` for the owner if not filed yet.
Blockers/questions: none.
Last verification: 2026-11-20, vitest reviews-authors/-rederive/-workflow/-store/-auto-merge/-conflicts/-verdicts, agent-auto-merge, agent-cowriter-review, agent-review/-link/-server, console-review, agent-journal-review: 249 passed; finisherd typecheck clean; check-file-size ok.
