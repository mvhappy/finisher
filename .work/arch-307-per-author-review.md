# arch-307-per-author-review (#307, arch D42)

Goal: review items, drops, limited merges, auto-merge gates per author within a shared branch;
a shared branch archived only when no writer session is live; sole writers unchanged.
Plan: `docs/superpowers/plans/2026-11-19-arch-same-branch.md` Task #307 (design decided by
Fable, no escalation).
Status: plan steps 1-6 implemented test-first (engine include, reviews 0003, scope/workflow,
  re-derivation, agent side, auto-merge); specs step not done (owner's).
Next step: spec notes (sp5 §8.1, §8.2, §8.4, agent §5.4, §6.5, sp4 §4.5), full set + e2e,
  independent review, land.
Blockers/questions: none. Parked overlap: `apps/finisherd/src/handlers.ts` (one changed line:
  `sessionOf` on `reviewHandlers`); `liveWriters` bound in `agent/wiring.ts` beside the review
  link, not in handlers.ts. `reviews-workflow`, `reviews-conflicts`, `agent-review-link`,
  `cli_review.rs` pass unedited.
Last verification: vitest agent-* reviews-* (112 files) pass; cargo test fin-store
  review_plan_include + merge, fin cli_review pass; clippy fin-store/fin-node clean; tsc
  finisherd + contracts clean; file-size, registry, sdk-surface and cheap JS gates pass.
