# arch-367-archive-sweep
Goal: #367 archive a fully merged root whose last-end check was skipped (failed joiner open, crash, request that opened nothing).
Status: implemented; review rounds B1-B4, C1-C2 and the merge-archive mark (marked right after its own write, before its read) fixed; awaiting re-review and merge into sp4c-edit-breadth.
Next step: re-review the branch; merge it; close #367 citing the merge commit.
Blockers/questions: none.
Last verification: 2026-11-20 typecheck ok; vitest on 12 files (reviews-sweep, agent-archive-sweep, reviews-store, reviews-authors, reviews-conflicts, reviews-workflow, agent-review-link, agent-cowriter-review, reviews-auto-merge, reviews-rederive, reviews-rederive-failures, reviews-drop-group) 238 passed; check-file-size ok; git diff --check ok.
