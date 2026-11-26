# fu-76-keychain-wait

Goal: #76: at start, wait on a Keychain dialog (the same call) instead of exiting after 2 s.
Status: built (fin-node keychain::Remembered + keychainWait, finisherd openSecretsAtStart);
spec 5 vault paragraph updated.
Next step: review, then an owner run on macOS (re-signed node, answer the dialog late).
Blockers/questions: none.
Last verification: cargo test -p fin-node --test vault (17 pass); vault vitest (20 pass); pnpm gates 56/57 (base check-worker-spawn only).
