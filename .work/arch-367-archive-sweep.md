# arch-367-archive-sweep
Goal: #367 archive a fully merged root whose last-end check was skipped (failed joiner open, crash, request that opened nothing).
Status: implemented; review blockers B1-B4 of a72f8765e fixed (archived-source merge marked, mark only an archive in effect, mark at the write inside the hold, candidate re-read and held to its item) plus tried-last ordering and the stated batch limit; awaiting re-review and merge into sp4c-edit-breadth.
Next step: re-review the branch; merge it; close #367 citing the merge commit.
Blockers/questions: none (the SessionCredentials.ended departure was accepted).
Last verification: 2026-11-20 typecheck ok; vitest on 12 files (reviews-sweep, agent-archive-sweep, reviews-store, reviews-authors, reviews-conflicts, reviews-workflow, agent-review-link, agent-cowriter-review, reviews-auto-merge, reviews-rederive, agent-archive-policy, agent-cowriter) 232 passed; check-file-size ok; git diff --check ok.
