# sp9-t50-content-language

## Goal
A project's content language: model field, `project.setContentLanguage`, `fin project set contentLanguage`, additive schema step 14 → 15 with the skew pin moved (#1173).

## Status
In review (fix round 1 done; the lead lands it).

## Next step: at merge, one of three cases
`P` in the patterns is `crates/fin-core/src/model crates/fin-core/src/upgrade crates/fin-core/src/ops crates/fin-core/tests crates/fin-plugin-api crates/fin-plugin-sdk apps/finisherd/src/analysis packages/preview/harness docs/specs`, and `X` (fixtures left out) is `-g '!**/fixtures/**' -g '!**/eval_corpus/**' -g '!**/upgrade_golden/**' -g '!**/harness/specs/**'`: paste both in.
1. Integration advanced, still at schema 14: set `third_party/skew-client.json` `commit` to the last schema-14 commit on integration's first-parent chain; run `FIN_SKEW_PIN_MAINLINE=1 node scripts/check-skew-pin.mjs`.
2. Another lane took 15: this step becomes 16 (`from` 15).
   - The number, in code and prose (15, and the synthetic step's 16): `rg -nw '15|16' P X | rg -i 'schema|version|→|real|step|floor|Some\(|json!|\b1[56]"?: |\bat 1[456]\b'`. Hits that mean something else (a decision, a task, a duration) stay.
   - The step's `from`: `rg -n 'additive\(14\)|CLIENT_TX_IDENTITY_FROM|FROM: u32 = 14|step_class\(14\)|identities_from|v >= 14|\(1\.\.14\)|real_rows|11 \| 14|client_tx_upgrades\(14\)|\bat 14\b' crates/fin-core` (and the `14` listed under `CLIENT_TX_IDENTITY_FROM`).
   - Stamped fixtures: `rg -l '"schemaVersion": ?15' crates packages`
   - Pin: the last commit at 15, with `schemaVersion: 15`. In `packages/preview/harness/skew-edits.json` the keys shift (theirs 15, this 16, the synthetic 17), with each key's label and the note.
   - Generated files hold the number too: `pnpm regen`, never by hand. Then re-capture the RPC fixtures (`pnpm --filter finisherd capture-rpc-fixtures`; keep only files whose change is the version) and re-pin the record hash in `crates/fin-core/tests/tx_via.rs`.
3. Their step is breaking: as case 2, and the floor becomes 15, so every floor pin moves too.
   - `rg -nw 14 P X | rg -i 'floor|min_?schema|minModelSchema|MIN_READER|below|needs|carries|Some\('`
   - In fixtures and generated files: `rg -l '(minSchemaVersion|minModelSchemaVersion|MODEL_FLOOR).{0,6}\b14\b' crates packages` (the RPC fixtures are re-captured, `MODEL_FLOOR` regenerated).
- After any case: `node scripts/check-golden-schema.mjs --base <integration>`, `check-generated-types`, `check-skew-pin`, `check-skew-features`, `check-registry`, `check-registries`, `check-handbook`, and the Playwright skew rows.

## Blockers/questions
- For a consumer of change reports (anything that switches on `EntityKind`): kind `project` needs its arm or key; its `id` is a member's key (`contentLanguage`), never an entity id to look up (it means: re-read the project's own part); the change is always `updated` with `path` equal to `id` and no `track`, also from or to unset; key on `(kind, id)`, since a later project setting reuses the kind; a pending local op gives the same entry; a client one schema behind never receives it.
- The op refuses `und` in any case; `und-Latn` and the like are held as written (the server reads only the exact `und` as "none asked"). Owner's call whether they are refused too.

## Last verification
2026-12-05, macOS, at `2a8f5bb7f` (the commit after it is this file), all green:
- `cargo test --locked -p fin` with a fresh fin-node build and no `FIN_NODE_ALLOW_STALE`: 416 + 566 passed, none ignored.
- `cargo test --locked -p fin-core -p fin-store -p fin-wasm -p fin-plugin-api -p fin-plugin-sdk`: 4235 passed; fin-core with `test-skew-additive` 1877, with `test-skew-breaking` 1868.
- vitest (finisherd analysis-run files, plugin-sdk, core-types, contracts, fin-node client-ahead, preview write and skew-edits): 512 passed, 2 skipped.
- `check-golden-schema --base b45964b1c` ("14 → 15: 0 stale, 2 exempt"), `check-generated-types`, `check-skew-pin` (also with `FIN_SKEW_PIN_MAINLINE=1`), `check-skew-features`, `check-registry`, `check-registries`, `check-handbook`, `check-typecheck`, `cargo fmt --all --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, `node scripts/gates.mjs --fast` (36 of 36); `pnpm regen` rewrites nothing.
- Playwright `harness skew`: 33 passed (11 rows in Chromium, Electron and Electron with open codecs), the pinned schema-14 client among them.
