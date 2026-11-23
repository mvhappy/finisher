# arch-303-seen-rev-field

Goal: seen-rev plan Task 1 (D41 #303) plus the owner's 2026-11-23 riders: optional `Tx.seenRev`, `Tx.stack` (D44 #309, declared only) and reserved `Tx.subject` (+ `subject_id_ok`), riding the schema 8 -> 9 step. Stacked on `arch-d40-schema9`; merges with that stack, never after it.
Status: fields, fin-core literals, copied_intent clearing them, tests (`crates/fin-core/tests/tx_fields.rs`), sub-project 4 §3.2 note; merged with the schema 9 tip and, at the end, the workspace-wide Tx literal sweep (`seen_rev/stack/subject: None`) plus `large_enum_variant` allows on StoreEvent, EngineEvent, TxStatus (agreed with the schema 9 stream, which skips its own sweep). Generated types are left to the schema 9 stream's Task 10.
Next step: Codex review; then the schema 9 stream merges it into `arch-d40-schema9`. #309 Task 6 (undo per person) stacks on it.
Blockers/questions:
- `subject_id_ok` is not wired; fin-node `parse_tx` refuses a client-sent `subject` and `stack` in #309 Task 6.
- Event journal (`events/intent.rs`) ignores all three; decide with #303 Task 3 whether `seenRev` is journaled.
Last verification: cargo check --workspace --all-targets clean; clippy -D warnings clean on fin-core, fin-store, fin-node, fin, fin-plugin-test; cargo test fin-core, fin-store, fin-node, fin: 3046 passed, 0 failed (FIN_SKIP_SERVER_TESTS=1); cargo fmt --check clean; crates/fin/tests/fixtures unchanged.
