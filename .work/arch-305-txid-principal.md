# arch-305-txid-principal (#305)

Goal: txId dedupe scope includes the principal (record author), D3; plan Task #305.
Status: store fix, author-before-kind, reprobe author, fin Local compare done; credentialed
  resend dropped after the Codex review (unsafe); credentialed fin replay = owner question #339.
Next step: land.
Blockers/questions: #339 (owner): should auth.whoami name the stamped author? Not blocking #305.
Follow-ups filed: #339 (credentialed fin replay), #340 (tx.commit kind, reprobe branch).
Last verification (2e509cb41 + size fix): cargo test --workspace 598 suites ok, 1 fin-workers
  spawn EAGAIN (environment; branch does not touch it); pnpm test 325 files ok + 2 needing
  CARGO_TARGET_DIR re-run ok; gates 40/41, file-size fixed after; pnpm e2e ok; Codex re-review: no blockers.
