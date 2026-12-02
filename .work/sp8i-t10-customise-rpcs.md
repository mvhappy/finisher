# sp8i-t10-customise-rpcs

## Goal
8I Task 10: `customise.get`, `customise.names`, `customise.set` (plan `docs/superpowers/plans/2026-11-28-sub-project-8i-customisation.md`).

## Status
- Built: contracts `customise.ts` + `rpc/customise.ts`, audit kind `customise.set`; finisherd `customise/{handlers,set-check,write,rpc}.ts`, `LayerWriter` on `CustomiseTag`, `patchSection` takes a function patch; index and mirror registries regenerated (`gen-registries.mjs`, both stages).
- Pure tests green on the Mac (`customise-rpc.test.ts` 57/57); contracts suite green.
- Fifth review fixed: `projectDirs` holds the canonical folder resolved once at resolution (authorize checks it as captured); tests pin the snapshot's folder for `set` and FIFO order behind a late write.
- Fourth review fixed: `projectDirs` captured for open and closed projects and used by get/names/set and the queued write (none captured: no project read or written), `LATE` audited `unknown` and refused `late` (no hash recovery, no trust move), per-target FIFO with aborted waiters removed, `active: null` is unset, size after shape in `set`, staging-time swap and remember EACCES tests.
- Third review fixed (item 3 rejected, window documented): `indexedDirs` carried to the handler, project identity in the write job, LATE re-read, missing `active` is unset, snapshot size rule, aborted waiters free slots, I/O errors not `changed`.
- Codex re-review (6 blockers, 1 optional) fixed: `fix(chain)` indexedDir roots check, `fix(agent)` re-check before rename/removal, `fix(customise)` project identity, queue bound + cancel + audit in the write's turn, raw `local` edits, per-layer `tooLarge`, wired-handler and trusted-`none` tests.
- Codex review (6 blockers, 2 optional) fixed in one `fix(customise)` commit: personPresent audience, `projectReach` resolver, per-target write queue, O_NOFOLLOW comparison in `writeFileAsk`, trust CAS (`RuleStore.moveCustomiseTrust`), reader-cap and value-size refusals, disabled plugins' keys, alias audit keys, field-only edits, `profiles.active` user/local only.

## Next step
- Linux: `pnpm regen` check (index + mirror written on the Mac; the Rust schema export untouched), `pnpm test` (whole finisherd suite: payload fixtures, `every_rpc_is_named_or_rpc_only`, protocol/scope tests over every RPC), `pnpm gates`, `cargo test -p fin-core` (`names_rpc_gen.rs` gained three names); the path-worker and remember tests (`writeFileAsk` now compares through an `O_NOFOLLOW` fd) and the chain tests (new resolver `projectReach`, facts `indexedDir`/`projectDirs`); the real `SavedPrompts` with no captured folder (the Mac's pure run cannot load it: `saved-prompts.ts` reaches the native module); `agent-saved-prompts*` (`list(projectId, dir?)`).

## Blockers/questions
- None.

## Last verification
- Mac (after fifth-review fixes): pure vitest 153 passed (1 native-only failure, pre-existing), contracts vitest 269 passed, tsc finisherd + contracts clean, biome clean, gates private-door, principal-kind, file-size, test-waits, registries, envelopes, registry, cloud-imports, module-escapes, error-ledger green.
