# arch-303-seen-rev-field

Goal: seen-rev plan Task 1 (D41 #303) plus the owner's 2026-11-23 riders: optional `Tx.seenRev`, `Tx.stack` (D44 #309, declared only) and reserved `Tx.subject` (+ `subject_id_ok`), riding the schema 8 -> 9 step. Stacked on `arch-d40-schema9`; merges with that stack, never after it.
Status: fields, literals, copied_intent clearing them, tests (`crates/fin-core/tests/tx_fields.rs`), regenerated types and the sub-project 4 §3.2 note committed.
Next step: review; then merge into `arch-d40-schema9` (owner/A1's call) before the step to 9 publishes.
Blockers/questions:
- A1: schema-9 Task 8 compatibility fixtures should gain a record with `seenRev` and one without (plan review fix, finding 7); upgrade golden/fixtures are A1's, not touched here.
- `subject_id_ok` is not wired: no tx field check outside strict.rs/upgrade validates values. Recommend fin-node `parse_tx` (or the chain) refuse a client-sent `subject` (and `stack`, #309 Task 6) once fin-node builds.
- Event journal (`events/intent.rs`) ignores all three; decide with #303 Task 3 whether `seenRev` is journaled.
- Three fin-store enums (StoreEvent, EngineEvent, TxStatus) now allow clippy::large_enum_variant (Tx +64 bytes); A1's Task 9 rework of them may box instead.
Last verification: cargo test -p fin-core -p fin-store 2137 passed (FIN_SKIP_SERVER_TESTS=1); clippy fin-core/fin-store --all-targets -D warnings ok; rustfmt --check on changed files ok; check-file-size ok; check-generated-types ok; cargo check --tests ok for fin-eval, fin-fonts, fin-plugin-test, fin-wasm, fin-workers, fin-store-xhost, fin-journal (all targets), fin-plugin-api, fin-plugin-sdk; fin, fin-node, fin-compositor, fin-probe fail only on the base's Task 9 asset `path` -> `location` errors. finisherd agent-approvals test not run (no `pnpm test` here).
