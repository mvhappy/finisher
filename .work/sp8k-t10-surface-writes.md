# sp8k-t10-surface-writes (Gitea #919, plan 8K Task 10)

## Goal
Surface writes through action references: `plugin.ui.act`, the shell's `plugin.ui.confirm`, `plugin.ui.actions`, `plugin.ui.card`, `plugin.ui.edit.set|list`; `clientContext` on `plugin.command.run`.

## Status
- Implemented, merged up to sp4c-edit-breadth (#918 landed); first test run's failures fixed (1f1817af8).
- Opus review of 1f1817af8: items 1-7 and the nits fixed in one commit (state revisions, token bound and one token per write, held concurrent test, card refusal tests, shared bound copy, direct id lookup, fin-errors docs and `UiActionOrigin`).

## Next step
Verify the review fixes: regen (fin-errors `UiActionOrigin`), addon, tsc, the new `plugin-ui-mint.test.ts`, `plugin-ui-confirm*`, plugin-ui-*, plugins-command*, contracts vitest, fin-errors tests, clippy, fmt, `pnpm gates`; commit the regenerated files.

## Blockers/questions
Heavy queue on this host is long; runs go through detached `systemd-run` units.

## Last verification
1f1817af8 phase 1: new tests and neighbours green after fixes; review fixes not yet run.
