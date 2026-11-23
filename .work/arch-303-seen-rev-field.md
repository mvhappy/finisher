# arch-303-seen-rev-field

Goal: seen-rev plan Task 1 (D41 #303) plus the owner's 2026-11-23 riders: optional `Tx.seenRev`, `Tx.stack` (D44 #309, declared only) and reserved `Tx.subject` (+ `subject_id_ok`), riding the schema 8 -> 9 step. Stacked on `arch-d40-schema9`; merges with that stack, never after it.
Status: fin-core only (agreed with the schema 9 stream): fields, fin-core literals, copied_intent clearing them, tests (`crates/fin-core/tests/tx_fields.rs`), regenerated types, sub-project 4 §3.2 note. Literals outside fin-core are the schema 9 stream's (its Task 9), so the workspace beyond fin-core does not build on this branch alone.
Next step: Codex review; then the schema 9 stream merges it into `arch-d40-schema9`. #309 Task 6 (undo per person) stacks on it.
Blockers/questions:
- Schema 9 stream: record_v8 refuses a record labelled 8 holding `seenRev`/`stack`/`subject` (shapes sent by lane C); fin-store enums StoreEvent, EngineEvent, TxStatus trip clippy::large_enum_variant once their literals compile (Tx +64 bytes): box or allow.
- Rider compatibility cases (record with and without `seenRev`) go in a lane C test file `crates/fin-core/tests/upgrade_v9_riders.rs`, not in the schema 9 goldens.
- `subject_id_ok` is not wired; fin-node `parse_tx` refuses a client-sent `subject` and `stack` in #309 Task 6.
- Event journal (`events/intent.rs`) ignores all three; decide with #303 Task 3 whether `seenRev` is journaled.
Last verification: after the trim, cargo test -p fin-core all passed; clippy -p fin-core --all-targets -D warnings ok. Before the trim: fin-core + fin-store 2137 passed; check-file-size, check-generated-types ok.
