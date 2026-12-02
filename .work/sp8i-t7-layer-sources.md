# sp8i-t7-layer-sources

## Goal
8I Task 7: layer sources, the `@local` packs and the `customise` store (plan `docs/superpowers/plans/2026-11-28-sub-project-8i-customisation.md`).

## Status
- Built: `customise/{paths,doc,store,local-packs,sources,wiring}.ts`, chain `customise` 0001, `content.ts` `useLocal`, `provenance.ts` `personPack`/`personClass`, one `main.ts` call.
- Tests: `customise-sources.test.ts` (9), `customise-local-packs.test.ts` (4); a dev row's facts are read live, never kept.

## Next step
- Review; then Task 8 fills `SourcesDeps.project` (the project file under `customiseHash`).

## Blockers/questions
- `local_pack_styles_served_by_content_get` imports `plugins/content.ts`, which loads fin-node: not run on a host without the native build (passed here with fin-node mocked).

## Last verification
- Pure vitest (archive config): 45 pass, 1 needs fin-node. `tsc --noEmit` (finisherd) clean. Gates: private-door, principal-kind, file-size, test-waits, registries, module-escapes, strip-types, cloud-imports pass.
