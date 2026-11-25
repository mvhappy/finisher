# l4-192-plugin-guards (#192)

## Goal
OD2 (a): a guarding plugin whose store folder is missing stays enabled and fails closed
("plugin files missing: reinstall"); old `userMessage {trigger: hook}` nodes replay escaped;
spec §4.6/§6.3/§6.5/§13 record what was built.

## Status
- Done and tested; awaiting the coordinator's review and landing into sp4c-edit-breadth.
- Base `home/sp4c-edit-breadth` moved since branching (no overlapping files).

## Next step
- Coordinator: review, merge (the merge commit deletes this file), close #192 after merge.

## Blockers/questions
- Owner question: registry revocation (enabled:false) still lifts guards; spec §4.6 part 3
  keeps it ("stays as written") until 8I records who disabled a row. Not changed here.

## Last verification
- vitest: plugins-hooks, plugins-review, plugins-lifecycle, plugins-bundled, plugins-dev,
  agent-builtin-loop (138 pass); hooks-engine/-review/-context/-session/-chain pass.
- New tests fail on the old source (5 red). `pnpm typecheck` (apps/finisherd): pass.
