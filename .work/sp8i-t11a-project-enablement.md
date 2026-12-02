# sp8i-t11a-project-enablement

## Goal
8I Task 11a: per-project enablement (intersection), `plugin.project.set|list`, offer filters on commands, content, analyzers and `media.templates`; project file `recommend` as review items. Hooks and pins untouched (11b owns the person's hook stop).

## Status
- Implemented; review points 1-8 fixed; Linux run's 5 branch failures fixed (RPC_ONLY, requestedBy wire key, plugins chain pins).
- Migration is plugins 0013 here; integration already has 0013 (8J): renumber at merge; `formatVersion` and the test pins follow `PLUGINS_MIGRATIONS` (`plugins/tables.ts`).
- `managed` forbids: plan now gives `forbid.plugins` without a project to Task 11b and `forbid.kinds` to new Task 11c (judge ruling); after this entry lands, `tasks add --plan` the 11c heading.

## Next step
- Linux run: `rtk pnpm test` (native: `plugins-project-offer.test.ts`, `media-templates.test.ts`, `agent-trust.test.ts`), `rtk pnpm gates`, `FIN_REQUIRE_SERVER=1 rtk cargo test --workspace`.
- Merge into integration with the migration renumbered.

## Blockers/questions
- None.

## Last verification
- 2026-12-02 Mac: `tsc --noEmit` clean; `agent-command-of.test.ts` 17 pass. Linux at `0988c80c8`: gates 66/66; vitest 5 branch failures (fixed after), plus fin-errors `ELOOP` (T10's, not this branch).
