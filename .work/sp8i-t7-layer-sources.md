# sp8i-t7-layer-sources

## Goal
8I Task 7: layer sources, the `@local` packs and the `customise` store (plan `docs/superpowers/plans/2026-11-28-sub-project-8i-customisation.md`).

## Status
- Built: `customise/{paths,doc,store,local-packs,local-content,kernel-names,sources,wiring}.ts`, chain `customise` 0001, `content.ts` `useLocal`, `provenance.ts` `personPack`/`personClass`, one `main.ts` call.
- Fourth review: clippy allow-list names `registry/manifest_read.rs`; a validator `fileMissing`/`missing` for a staged file is transient (`lookupFailed`), not kept; N-API test for the `IO_ERROR` rejection; canonical template test tells canonical from raw; oversize test proves no file is read.
- Third review: native `validateManifest` rejects `IO_ERROR` for a manifest that is there but unreadable (only NotFound is `missing`); staged-copy removal injectable (no POSIX-permission test); oversize packs refused from metadata, settled; canonical tests cover a positional `text` and the exported template. Races needing a concurrent same-user writer rejected (fc §4.2).
- Second review's 7 points fixed: no link from server data to a pack or the staging folder, dangling managed link fails closed, canonical styles/templates via new native `Registry.canonicalStyle`/`canonicalTemplate`, transient staging/validator failures and cleanup errors never kept, `messages/` path, robust preset pin.
- First review's 8 blockers fixed (links refused, validated bytes served, managed non-object fails closed, snapshot keyed on pack digest and never kept racy, managed lock on `profiles.active` applied, kernel caption presets, transient pack failures retried, production-shaped fixtures).

- Gate 3 (`agent-critic-identity.test.ts` `no_literal_role_or_plugin_id_in_host_code`): the person packs' ids are derived from the `local` publisher and the layer in `provenance.ts`, no pack-id literal in host code.

## Next step
- Native Linux build and run: `cargo test -p fin-node canonical_ missing_manifest` (new), clippy, `packages/fin-node/test/registry.test.ts` `validate_manifest_offline`, `customise-local-packs.test.ts` with the real binary (incl. `local_pack_style_is_canonical_as_installed`, skipped without it); then Task 8 fills `SourcesDeps.project`.

## Blockers/questions
- `local_pack_styles_served_by_content_get` loads fin-node: not run on a host without the native build (passed here with fin-node mocked). Elsewhere the local-packs tests use a fake validator when the binary does not load.

## Last verification
- Pure vitest (archive config): 60 pass, 1 skipped (native decoder), 1 needs fin-node; rustfmt --check on content.rs. finisherd `tsc --noEmit` clean. Gates: private-door, principal-kind, file-size, test-waits, registries, module-escapes, strip-types, cloud-imports, worker-spawn, test-secrets, rust-fmt, sdk-surface, clippy-config pass.
