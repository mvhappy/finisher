# sp8i-t11a-project-enablement

## Goal
8I Task 11a: per-project enablement (intersection), `plugin.project.set|list`, offer filters on commands, content, analyzers and `media.templates`; project file `recommend` as review items. Hooks and pins untouched (11b owns the person's hook stop).

## Status
- Implemented; review points 1-8 fixed. Pure and contracts tests green on the Mac.
- Migration is plugins 0013 here; integration already has 0013 (8J): renumber at merge (and bump `formatVersion`).
- Unowned in 8I (plan As built note): `managed` `forbid.plugins` without a project, `forbid.kinds`.

## Next step
- Linux run: `rtk pnpm test` (native: `plugins-project-offer.test.ts`, `media-templates.test.ts`, `agent-trust.test.ts`), `rtk pnpm gates`, `FIN_REQUIRE_SERVER=1 rtk cargo test --workspace`.
- Merge into integration with the migration renumbered.

## Blockers/questions
- None.

## Last verification
- 2026-12-02 Mac: finisherd + contracts `tsc --noEmit` clean; contracts vitest 273 pass; pure vitest 175 pass, 1 fail (pre-existing native-only `local_pack_styles_served_by_content_get`); `pnpm gates` 64/66, the 2 failing are native (`check-native-deps`, `cargo clippy`).
