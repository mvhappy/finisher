# sp9-t50-content-language

## Goal
A project's content language: model field, `project.setContentLanguage`, `fin project set contentLanguage`, additive schema step 14 → 15 with the skew pin moved (#1173).

## Status
In review (fix round 1 done; the lead lands it).

## Next step: at merge, one of three cases
1. Integration advanced, still at schema 14: set `third_party/skew-client.json` `commit` to the last schema-14 commit on integration's first-parent chain; run `FIN_SKEW_PIN_MAINLINE=1 node scripts/check-skew-pin.mjs`.
2. Another lane took 15: this step becomes 16 (`from` 15).
   - Every place holding the step's number: `rg -n 'REAL_SCHEMA_VERSION|additive\(14\)|CLIENT_TX_IDENTITY_FROM|FROM: u32 = 14|step_class\(14\)|identities_from|v >= 14|\(1\.\.14\)' crates`
   - Prose and comments: `rg -n 'schema 15|14 → 15|model schema 15|schema step 15' crates apps docs packages/preview/harness`
   - Stamped fixtures: `rg -l '"schemaVersion": ?15' crates packages`
   - Pin: the last commit at 15, with `schemaVersion: 15`. `packages/preview/harness/skew-edits.json` keys shift (theirs 15, this 16, the synthetic 17).
   - Then `pnpm regen`, re-capture the RPC fixtures (`pnpm --filter finisherd capture-rpc-fixtures`; keep only files whose change is the version), re-pin the record hash in `crates/fin-core/tests/tx_via.rs`.
3. Their step is breaking: as case 2, and the floor becomes 15, so every floor pin moves too.
   - `rg -n 'minSchemaVersion|minModelSchemaVersion|MODEL_FLOOR|MIN_READER_SCHEMA' crates packages/plugin-sdk/src/generated`
   - Tests pinning the floor in bytes: `record`, `tx_via` (with its hash), `newer_format`, `generator_skew`, `transition_skew`, `caption_pin_skew`, `content_language` in `crates/fin-core/tests`.
- After any case: `node scripts/check-golden-schema.mjs --base <integration>`, `check-generated-types`, `check-skew-pin`, `check-skew-features`, `check-registry`, `check-registries`, `check-handbook`.

## Blockers/questions
- The diff's new entity kind `project` (id and path `contentLanguage`) is on the wire in `CommittedTx.diff`: confirm clients one schema behind tolerate it (the Playwright skew rows).
- `fin project set` refuses only the exact tag `und`; `und-Latn` and the like are held as written.

## Last verification
See "Fix round 1" in the task report of the sub-project's ledger.
