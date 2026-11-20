# arch-307-per-author-review (#307, arch D42)

Goal: review items, drops, limited merges, auto-merge gates per author within a shared branch;
a shared branch archived only when no writer session is live; sole writers unchanged.
Plan: `docs/superpowers/plans/2026-11-19-arch-same-branch.md` Task #307 (Fable, no escalation).
Status: implemented (reviews 0003 `author`, `scopeOf`, two-pass plan with fin-store
  `review_plan_including`, per-author decide/merge/close, rederive coverage, shared-source
  archive rule via `liveWriters`, per-author `notOwnBranch`, review-link by author); spec notes
  in sub-project 5 §8.1/§8.2/§8.4, sub-project 7 §5.4/§6.5, sub-project 4 §4.5.
Review fixes (2026-11-20): strictness also from `session_txs` writers of the root (`Planner.scope`,
  one for every reader); rewind `scopeChanged`; archive re-read + unarchive; join refuses an
  archived root (`BRANCH_ARCHIVED`); a replan-stale view answers stale without a plan.
Next step: spec notes for the review fixes (owner), full set + e2e, land; file follow-up issues.
Blockers/questions: none. `handlers.ts` (parked): one line.
Last verification (2026-11-20): Codex review rounds: 5 + 3 + 1 + 1 blockers fixed test-first
  (agent-store strictness, scopeChanged, archive/join two-sided check, stale view, truncation,
  restore semantics); limits documented in sub-project 5 §8.1/§8.2. Full set: gates 42/42;
  pnpm test 342 files; e2e pass (an earlier journal-purge miss passed on re-run); clippy 0;
  cargo test 5388 pass + #348 flake; review-area vitest 240 pass on the final commit.
  After merging integration: gates 0, pnpm test 344 files, clippy 0, cargo 5417 + #348; e2e: the
  auth scenario's journal-after-purge check failed in the full run, passes alone 3/3 (flake issue).
