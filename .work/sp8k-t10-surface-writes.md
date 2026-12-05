# sp8k-t10-surface-writes (Gitea #919, plan 8K Task 10)

## Goal
Surface writes through action references: `plugin.ui.act`, the shell's `plugin.ui.confirm`, `plugin.ui.actions`, `plugin.ui.card`, `plugin.ui.edit.set|list`; `clientContext` on `plugin.command.run`.

## Status
- Implemented, merged up to sp4c-edit-breadth (#918 landed).
- Opus review of 1f1817af8 fixed (0e00a86a3); re-review of 0e00a86a3 fixed: B2 regen (c2f200d90), B1/O1/O2/O3/O5/nit (097abb149 line).

## Next step
Verify the final commit: regen (CommandRun.generation changes core-types; commit the output), addon, tsc, fmt, plugin-ui-confirm*, plugin-ui-mint, plugin-ui-*/plugins-command* neighbours, contracts vitest, fin-plugin-api/fin-errors/fin-plugin-test tests, clippy, `pnpm gates`, red run on 0e00a86a3 sources.

## Blockers/questions
Heavy queue on this host is long; runs go through detached `systemd-run` units.

## Last verification
0e00a86a3 phase 2 in progress (fmt, regen green); re-review fixes not yet run.
