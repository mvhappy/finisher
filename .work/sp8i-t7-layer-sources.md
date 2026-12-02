# sp8i-t7-layer-sources

## Goal
8I Task 7: layer sources, the `@local` packs and the `customise` store (plan `docs/superpowers/plans/2026-11-28-sub-project-8i-customisation.md`).

## Status
- Built: `customise/{paths,doc,store,local-packs,local-content,kernel-names,sources,wiring}.ts`, chain `customise` 0001, `content.ts` `useLocal`, `provenance.ts` `personPack`/`personClass`, one `main.ts` call.
- Second review's 7 points fixed: no link from server data to a pack or the staging folder, dangling managed link fails closed, canonical styles/templates via new native `Registry.canonicalStyle`/`canonicalTemplate`, transient staging/validator failures and cleanup errors never kept, `messages/` path, robust preset pin.
- First review's 8 blockers fixed (links refused, validated bytes served, managed non-object fails closed, snapshot keyed on pack digest and never kept racy, managed lock on `profiles.active` applied, kernel caption presets, transient pack failures retried, production-shaped fixtures).

## Next step
- Native Linux build and run: `cargo test -p fin-node canonical_` (new), `customise-local-packs.test.ts` with the real binary (incl. `local_pack_style_is_canonical_as_installed`, skipped without it); then Task 8 fills `SourcesDeps.project`.

## Blockers/questions
- `local_pack_styles_served_by_content_get` loads fin-node: not run on a host without the native build (passed here with fin-node mocked). Elsewhere the local-packs tests use a fake validator when the binary does not load.

## Last verification
- Pure vitest (archive config): 58 pass, 1 skipped (native decoder), 1 needs fin-node; rustfmt --check on content.rs. finisherd `tsc --noEmit` clean. Gates: private-door, principal-kind, file-size, test-waits, registries, module-escapes, strip-types, cloud-imports, worker-spawn, test-secrets, rust-fmt, sdk-surface pass.
