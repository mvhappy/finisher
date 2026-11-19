# arch-305-txid-principal (#305)

Goal: txId dedupe scope includes the principal (record author), D3; plan Task #305.
Status: store + fin fixes done, targeted tests green (server tests ran).
Next step: full set, Codex review, land.
Blockers/questions: none.
Follow-up filed: #339 (credentialed keyed --dry-run).
Last verification: cargo test -p fin-store; -p fin --bin fin, --test cli_idem_semantics, --test agent_session: pass; clippy clean.
