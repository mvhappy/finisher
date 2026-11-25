# l4-192-plugin-guards (#192)

## Goal
OD2 (a): a guarding plugin whose store folder is missing stays enabled and fails closed
("plugin files missing: reinstall"); old `userMessage {trigger: hook}` nodes replay escaped;
spec §4.6/§6.3/§6.5/§13 record what was built.

## Status
- Done, review round 1 fixed (mid-dispatch files, refill tree check, bundled refill at start,
  `.manifest` audit id, corrupt grants, stale comment). Awaiting the coordinator's review.
- Bundled gap resolved: bundled sync re-places a missing folder at start (switch kept); notice
  and fix say to restart, not `plugin install`.
- Base `home/sp4c-edit-breadth` moved since branching (no overlapping files).

## Next step
- Coordinator: review and land into sp4c-edit-breadth (the merge commit deletes this file).

## Blockers/questions
- #192 stays open for the revocation item (8I): a registry revocation still lifts guards
  (spec §4.6 part 3); the coordinator edits the issue.
- Residual (spec §4.6 part 3, §6.5): a folder emptied in part, or deleted between a handler's
  check and its job's start, is a single `unavailable` failure: `onTimeout: allow` passes it
  outside PreMerge/PreRender (OD1).

## Last verification
- vitest: plugins-hooks, plugins-review, plugins-bundled, plugins-lifecycle, plugins-dev,
  agent-builtin-loop, contracts audit (154 pass); new tests red on the previous head (8).
- `pnpm typecheck` (apps/finisherd): pass.
