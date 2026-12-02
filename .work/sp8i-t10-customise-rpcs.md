# sp8i-t10-customise-rpcs

## Goal
8I Task 10: `customise.get`, `customise.names`, `customise.set` (plan `docs/superpowers/plans/2026-11-28-sub-project-8i-customisation.md`).

## Status
- Built: contracts `customise.ts` + `rpc/customise.ts`, audit kind `customise.set`; finisherd `customise/{handlers,set-check,write,rpc}.ts`, `LayerWriter` on `CustomiseTag`, `patchSection` takes a function patch; index and mirror registries regenerated (`gen-registries.mjs`, both stages).
- Pure tests green on the Mac (`customise-rpc.test.ts` 27/27); contracts suite green.
- Codex review (6 blockers, 2 optional) fixed in one `fix(customise)` commit: personPresent audience, `projectReach` resolver, per-target write queue, O_NOFOLLOW comparison in `writeFileAsk`, trust CAS (`RuleStore.moveCustomiseTrust`), reader-cap and value-size refusals, disabled plugins' keys, alias audit keys, field-only edits, `profiles.active` user/local only.

## Next step
- Linux: `pnpm regen` check (index + mirror written on the Mac; the Rust schema export untouched), `pnpm test` (whole finisherd suite: payload fixtures, `every_rpc_is_named_or_rpc_only`, protocol/scope tests over every RPC), `pnpm gates`, `cargo test -p fin-core` (`names_rpc_gen.rs` gained three names); the path-worker and remember tests (`writeFileAsk` now compares through an `O_NOFOLLOW` fd) and the chain tests (new resolver `projectReach`).

## Blockers/questions
- None.

## Last verification
- Mac (after review fixes): pure vitest 123 passed (1 native-only failure, pre-existing), contracts vitest 269 passed, tsc finisherd + contracts clean, biome clean, gates private-door, principal-kind, file-size, test-waits, registries, envelopes, registry, cloud-imports, module-escapes, error-ledger green.
