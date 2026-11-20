# arch-367-archive-sweep
Goal: #367 archive a fully merged root whose last-end check was skipped (failed joiner open, crash, request that opened nothing).
Status: implemented and green (reviews 0004 sourceArchived, archiveWhenFinished core, sweep.ts load + request triggers, SessionCredentials.ended, writersBound, underPolicy, spec §8.2 note); awaiting review and merge into sp4c-edit-breadth.
Next step: review the branch; merge it; close #367 citing the merge commit.
Blockers/questions: the failed-open hook is `SessionCredentials.ended` (bound in `startAgentReviews`), not `SessionBranchOps.ended`: runtime.ts builds the ops from an object literal without the link's `sessionEnded`, so the decided hook could not be wired without editing it. Confirm in review.
Last verification: 2026-11-20 typecheck ok; vitest on 17 files (reviews-*, agent-archive-*, agent-cowriter*, agent-review-link, agent-credentials, agent-auto-merge) 298 passed; check-file-size ok; git diff --check ok.
