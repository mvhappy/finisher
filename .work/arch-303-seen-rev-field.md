# arch-303-seen-rev-field

Goal: seen-rev plan Task 1 (D41 #303) plus the owner's 2026-11-23 riders: optional `Tx.seenRev`, `Tx.stack` (D44 #309, declared only) and reserved `Tx.subject` (+ `subject_id_ok`), riding the schema 8 -> 9 step. Stacked on `arch-d40-schema9`; merges with that stack, never after it.
Status: fields, fin-core literals, copied_intent clearing them, tests (`crates/fin-core/tests/tx_fields.rs`), sub-project 4 §3.2 note; merged with the schema 9 tip and, at the end, the workspace-wide Tx literal sweep (`seen_rev/stack/subject: None`) plus `large_enum_variant` allows on StoreEvent, EngineEvent, TxStatus (agreed with the schema 9 stream, which skips its own sweep). Generated types are left to the schema 9 stream's Task 10.
Next step: Codex review; then the schema 9 stream merges it into `arch-d40-schema9`. #309 Task 6 (undo per person) stacks on it.
Blockers/questions:
- `parse_tx` refusing a client-sent `subject` and `stack` is built on #309 Task 6's branch (`arch-309-undo-person`), which merges with this stack before schema 9 publishes; `subject_id_ok` stays unwired until the identity seam.
- Event journal (`events/intent.rs`) ignores all three; decide with #303 Task 3 whether `seenRev` is journaled.
Last verification: review follow-ups: cargo test -p fin-core --test tx_fields (12 passed), -p fin-store --test tx_seen_rev (1 passed); clippy -D warnings clean on fin-core, fin-store; cargo fmt --check clean; check-file-size clean. Earlier: workspace-wide check, clippy and tests of fin-core, fin-store, fin-node, fin clean (3046 passed).
