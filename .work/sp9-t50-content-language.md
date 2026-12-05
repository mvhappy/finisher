# sp9-t50-content-language

## Goal
A project's content language: model field, `project.setContentLanguage`, `fin project set contentLanguage`, additive schema step 14 → 15 with the skew pin moved (#1173).

## Status
Reviewed, merged with integration at `c47894980`, ready to land.

## Next step
Land through the queue. If integration moves before landing, merge it again (`merge:`, no rebase); then one of three cases applies:
`P` in the patterns is `crates/fin-core/src/model crates/fin-core/src/upgrade crates/fin-core/src/ops crates/fin-core/tests crates/fin-plugin-api crates/fin-plugin-sdk apps/finisherd/src/analysis packages/preview/harness docs/specs`, and `X` (fixtures left out) is `-g '!**/fixtures/**' -g '!**/eval_corpus/**' -g '!**/upgrade_golden/**' -g '!**/harness/specs/**'`: paste both in.
1. Integration advanced, still at schema 14: set `third_party/skew-client.json` `commit` to integration's head (the last schema-14 commit on its first-parent chain) and rebuild the old client (`node scripts/build-skew-client.mjs`). `node scripts/check-skew-pin.mjs` passes here; with `FIN_SKEW_PIN_MAINLINE=1` it answers `SKEW_PIN_NOT_LAST` on this branch (it walks the branch's own first-parent chain) and is judged on integration after landing, where the commit below the landing merge must be the pin.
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
2026-12-06, macOS, at `b2c722fd6` (the merge with `c47894980` and the pin; the commit after it is this file), all green:
- `cargo test --locked -p fin` with a fresh fin-node build and no `FIN_NODE_ALLOW_STALE`: 416 + 567 passed, none ignored.
- `cargo test --locked -p fin-core -p fin-store -p fin-wasm -p fin-plugin-api -p fin-plugin-sdk`: 4241 passed; fin-core with `test-skew-additive` 1878, with `test-skew-breaking` 1869.
- vitest (finisherd analysis-run files, plugin-sdk, core-types, contracts, fin-node client-ahead, preview write and skew-edits): 513 passed, 2 skipped.
- `check-golden-schema --base c47894980` ("14 → 15: 0 stale, 2 exempt"), `check-generated-types`, `check-skew-pin` (the mainline rule run against a simulated landing merge: passes with this pin, refuses the previous one), `check-skew-features`, `check-registry`, `check-registries`, `check-handbook`, `check-typecheck`, `cargo fmt --all --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, `node scripts/gates.mjs --fast` (36 of 36); `pnpm regen` rewrites nothing.
- Playwright `harness skew`: 33 passed (11 rows in Chromium, Electron and Electron with open codecs), the old client built at the new pin among them.
