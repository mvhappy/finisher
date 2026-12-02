# sp8i-t8-customise-file

## Goal
8I Task 8: `finisher.customise.json` and `customiseHash` in project trust (plan `docs/superpowers/plans/2026-11-28-sub-project-8i-customisation.md`).

## Status
- Built: `customise/project-file.ts` (read without following links, `customiseHash` over bytes + named profile's content hash, state vs trust, listing, `recommend` suggestions, `check`), `customise/tag.ts` (`CustomiseTag`, optional in `handler-ctx.ts`), agent 0023 (`project_trust.customiseHash`, formatVersion 23, reader floor 22), `RuleStore.trustCustomise`, `agent.rules.list` `projectCustomise` (people only), `agent.project.trust` `expectedCustomiseHash`, the `project trust` screen (`agent/console-customise.ts`), `resolve.ts` lists a project-layer path value `pathValue`, `sources.ts` fills `project.trusted` (`ProjectFiles.layer`).

- Codex review (5 blockers, 1 optional) fixed: audit schema takes `customiseHash`; agent-store pin 23; `customise/values.ts` (declaration check at every layer, project shape and path check, no recursion); `recommend` → review items moved to Task 11a in the plan.

- Codex re-review fixed: `customise/refs.ts` (Rust's id/ref grammar), kernel values checked at every layer and for `managed` locks (invalid lock locks at the default), project alias targets checked, Rust-exact ref lists and providers, lone surrogates refused; Task 11a note covers stale recommendations. Provider defaults are qualified contribution ids (decided; bare names refused in TS and in Rust `check_value`), checked at every layer; `profiles.active` only under `profiles` (`misplacedKey` under `values`); model ids refuse lone surrogates; ignored project aliases left out of `listNames`.

- Linux run at da0b94fd1 fixed: `agent.rules.list` synchronous without packs (agent-adopt-roots), agent-trust assertions match the wire, T7's gate-3 fix merged.

## Next step
- Linux: `cargo test -p fin-plugin-api` and clippy (`check_value` refuses a bare provider); run `agent-trust.test.ts` (`trust_binds_expected_customise_hash` now checks the audit row, the console test's project-file part) and the agent tests whose formatVersion pin moved to 23 (`agent-store`, `agent-adopt`, `agent-critic-identity`, `agent-eval-tag`, `agent-remember-lift`).
- Before merge: renumber agent 0023 if another branch took it first.

## Blockers/questions
- A pack profile cannot be installed until Task 13 adds `kind:profiles` to `HOST_FEATURES`, so the server-level tests use a profile not installed here; expansion is tested pure (`trust_screen_expands_profile`).

## Last verification
- Pure vitest (archive config): 95 pass, 1 skipped, 1 needs fin-node (pre-existing `local_pack_styles_served_by_content_get`). Contracts vitest 263 pass. `tsc --noEmit` clean (finisherd, contracts). Biome clean. Gates: private-door, principal-kind, commit-messages, file-size, test-waits, registries, envelopes, module-escapes, strip-types, cloud-imports, test-secrets.
