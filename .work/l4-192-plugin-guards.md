# l4-192-plugin-guards (#192)

## Goal
OD2 (a): a guarding plugin whose store folder is missing stays enabled and fails closed
("plugin files missing: reinstall"); old `userMessage {trigger: hook}` nodes replay escaped;
spec §4.6/§6.3/§6.5/§13 record what was built.

## Status
- Code and tests written: store-sync keeps guarding plugins enabled (+ start notices),
  hooks block `storeMissing`, same-version reinstall refills the folder, history re-frames
  old hook steers. Typecheck passes. Tests not run yet (native build in progress).

## Next step
- Run: agent-builtin-loop, plugins-review, plugins-hooks, plugins-dev, hooks-engine tests.

## Blockers/questions
- Owner question: registry revocation (enabled:false) still lifts guards; spec §4.6 part 3
  keeps it ("stays as written") until 8I records who disabled a row. Not changed here.

## Last verification
- `pnpm typecheck` (apps/finisherd): pass.
