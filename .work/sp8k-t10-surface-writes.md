# sp8k-t10-surface-writes (Gitea #919, plan 8K Task 10)

## Goal
Surface writes through action references: `plugin.ui.act`, the shell's `plugin.ui.confirm`, `plugin.ui.actions`, `plugin.ui.card`, `plugin.ui.edit.set|list`; `clientContext` on `plugin.command.run`.

## Status
- Implemented (code, migration 0015, error codes, spec fc §5.4 and §9, plan As-built note); stacked on sp8k-t9-ui-calls (#918), merged up to its head.
- tsc errors of the first build fixed (protocol `UiAction` renamed `UiActionRef`: fin-core's reserved event payload has that name); generated files not yet regenerated for the rename.
- New tests (`plugin-ui-confirm.test.ts`, `plugin-ui-confirm-server.test.ts`) not yet run: the addon's source stamp refused the one run.

## Next step
`pnpm regen`; build the addon; tsc; vitest the two new files, plugin-ui-*, plugins-command*, console-plugin and the RPC walkers (chain, protocol, plugins-scopes, protected, plugins-lifecycle); contracts vitest; fix until green; then clippy, fmt, registry/types/ledger checks, `pnpm gates`.

## Blockers/questions
Heavy queue on this host: two runs reached the 2 h background limit while waiting for a slot.

## Last verification
Under heavy: regen ok; addon build ok; cargo test fin-plugin-api, fin-errors (lib) ok; tsc contracts ok; tsc finisherd failed (fixed since, unverified).
