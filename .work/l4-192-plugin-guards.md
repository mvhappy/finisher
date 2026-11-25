# l4-192-plugin-guards (#192)

## Goal
OD2 (a): a guarding plugin whose store folder is missing stays enabled and fails closed
("plugin files missing: reinstall"); old `userMessage {trigger: hook}` nodes replay escaped;
spec §4.6/§6.3/§6.5/§13 record what was built.

## Status
- Awaiting the coordinator's review and landing into sp4c-edit-breadth (base moved since
  branching; no overlapping files).

## Next step
- Coordinator: review and land (the merge commit deletes this file).

## Blockers/questions
- #192 stays open for the revocation item (8I): a registry revocation still lifts guards
  (spec §4.6 part 3); the coordinator edits the issue.
- Residual (spec §4.6 part 3, §6.5, §13): a store folder emptied in part (entry file deleted,
  folder still there) is a single failure: `onTimeout: allow` passes it outside PreMerge/PreRender (OD1).

## Last verification
- vitest: plugins-hooks, plugins-review, plugins-bundled, plugins-lifecycle, hooks-engine,
  contracts audit (163 pass); round-2 tests red on b54ea9373 (5).
- `pnpm typecheck` (apps/finisherd): pass.
