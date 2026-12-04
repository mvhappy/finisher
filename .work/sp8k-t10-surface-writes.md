# sp8k-t10-surface-writes (Gitea #919, plan 8K Task 10)

## Goal
Surface writes through action references: `plugin.ui.act`, the shell's `plugin.ui.confirm`, `plugin.ui.actions`, `plugin.ui.card`, `plugin.ui.edit.set|list`; `clientContext` on `plugin.command.run`.

## Status
- Implemented (code, migration 0015, error codes, spec fc §5.4 and §9, plan As-built note); stacked on sp8k-t9-ui-calls (#918).
- Tests written: `apps/finisherd/test/plugin-ui-confirm.test.ts`, `plugin-ui-confirm-server.test.ts`; not yet run green.

## Next step
Regen, build the addon, tsc; run the two new test files and the plugin-ui/plugin-command neighbours; fix until green; full checks.

## Blockers/questions
None. Merge `sp4c-edit-breadth` once it contains #918.

## Last verification
None yet at this state.
