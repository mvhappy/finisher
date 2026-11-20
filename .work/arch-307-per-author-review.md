# arch-307-per-author-review (#307, arch D42)

Goal: review items, drops, limited merges, auto-merge gates per author within a shared branch;
a shared branch archived only when no writer session is live; sole writers unchanged.
Plan: `docs/superpowers/plans/2026-11-19-arch-same-branch.md` Task #307 (design decided by
Fable, no escalation).
Status: implementation not started.
Next step: implement test-first (plan steps), spec notes, full set + e2e, Codex review, land.
Blockers/questions: none. Parked overlap: `apps/finisherd/src/handlers.ts` (sp6e-j, sp6f-int,
  sp8c-v2, sp6b2): smallest additive edit only; tests `reviews-workflow`, `reviews-conflicts`,
  `agent-review-link` (u2-s1) must pass unedited.
Last verification: none yet.
