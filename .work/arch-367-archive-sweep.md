# arch-367-archive-sweep
Goal: #367 archive a fully merged root whose last-end check was skipped (failed joiner open, crash, request that opened nothing).
Status: implemented; review rounds B1-B4 and C1-C2 fixed (an end marks the newest merged item read under its hold; confirmed archives mark without a re-read); tried-set limits stated in spec §8.2; awaiting re-review and merge into sp4c-edit-breadth.
Next step: re-review the branch; merge it; close #367 citing the merge commit.
Blockers/questions: none.
Last verification: 2026-11-20 typecheck ok; vitest on 11 files (reviews-sweep, agent-archive-sweep, reviews-store, reviews-authors, reviews-conflicts, reviews-workflow, agent-review-link, agent-cowriter-review, reviews-auto-merge, reviews-rederive, reviews-rederive-failures) 226 passed; check-file-size ok; git diff --check ok.
