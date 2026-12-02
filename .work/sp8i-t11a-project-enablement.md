# sp8i-t11a-project-enablement

## Goal
8I Task 11a: per-project enablement (intersection), `plugin.project.set|list`, offer filters on commands, content and analyzers; project file `recommend` as review items. Hooks and pins untouched (11b owns the person's hook stop).

## Status
- Implemented and committed; pure and contracts tests green on the Mac.
- Migration is plugins 0013 here; integration already has 0013 (8J): renumber to 0014 at merge (and bump `formatVersion`).

## Next step
- Linux run: `rtk pnpm test` (incl. `plugins-project-offer.test.ts`, native), `rtk pnpm gates`, `FIN_REQUIRE_SERVER=1 rtk cargo test --workspace` (names_rpc_gen.rs regenerated).
- Review, then merge into integration with the migration renumbered.

## Blockers/questions
- None.

## Last verification
- 2026-12-02 Mac: finisherd + contracts `tsc --noEmit` clean; contracts vitest 273 pass; pure vitest all pass except pre-existing native-only `local_pack_styles_served_by_content_get`; gates private-door, principal-kind, file-size, test-waits, registries, envelopes, typecheck and others ok.
