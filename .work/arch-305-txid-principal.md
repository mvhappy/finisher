# arch-305-txid-principal (#305)

Goal: txId dedupe scope includes the principal (record author), D3; plan Task #305.
Status: store fix + tests green; fin replay (builder.rs) implemented, its tests pending.
Next step: run fin unit/integration tests, full set, Codex review, land.
Blockers/questions: none.
Follow-up to file: dry-run `tx.commit` through fin (credentialed keyed --dry-run, decision 5).
Last verification: cargo test -p fin-store (all pass); clippy fin+fin-store clean.
