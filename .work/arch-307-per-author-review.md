# arch-307-per-author-review (#307, arch D42)

Goal: review items, drops, limited merges, auto-merge gates per author within a shared branch;
a shared branch archived only when no writer session is live; sole writers unchanged.
Plan: `docs/superpowers/plans/2026-11-19-arch-same-branch.md` Task #307 (Fable, no escalation).
Status: implemented (reviews 0003 `author`, `scopeOf`, two-pass plan with fin-store
  `review_plan_including`, per-author decide/merge/close, rederive coverage, shared-source
  archive rule via `liveWriters`, per-author `notOwnBranch`, review-link by author); spec notes
  in sub-project 5 §8.1/§8.2/§8.4, sub-project 7 §5.4/§6.5, sub-project 4 §4.5.
Next step: full set + e2e, Codex review, land; then file the follow-up issues (plan list).
Blockers/questions: none. `handlers.ts` (parked): one line.
Last verification: targeted (implementer, serial): fin-store review_plan_include 4 + merge 21;
  cli_review 10 (unedited); clippy fin-store/fin-node clean; agent-* + reviews-* vitest 112 files
  pass (parked tests unedited); tsc clean; cheap gates pass. reviews-authors + auto-merge 39 pass.
