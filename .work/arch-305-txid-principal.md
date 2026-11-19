# arch-305-txid-principal (#305)

Goal: txId dedupe scope includes the principal (record author), D3; plan Task #305.
Status: store fix, author-before-kind, reprobe author, fin Local compare done; credentialed
  resend dropped after the Codex review (unsafe); credentialed fin replay = owner question #339.
Next step: full set, Codex re-review, land.
Blockers/questions: #339 (owner): should auth.whoami name the stamped author? Not blocking #305.
Follow-ups filed: #339 (credentialed fin replay), #340 (tx.commit kind, reprobe branch).
Last verification: clippy fin+fin-store clean; cargo test -p fin-store pass; fin --bin fin and
  agent_session pass; cli_idem_semantics 2 EAGAIN connect flakes under load (re-run in full set).
