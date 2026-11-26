# fu-76-keychain-wait

Goal: #76: at start, wait on a Keychain dialog (the same call) instead of exiting after 2 s.
Status: built; review fixes in (per-key Remembered, start-only remembering via keychainAtStart,
writes/deletes forget a read, Refused fix text, hint per dialog, recoverStaged waits, fake
keychain test hook + chain tests); spec 5 vault paragraph updated.
Next step: owner lands into sp4c-edit-breadth; then an owner run on macOS (re-signed node, answer the dialog late).
Blockers/questions: none.
Last verification: cargo test -p fin-node --test vault (20 pass); clippy -D warnings (with and without test-hooks); vitest vault+env+exports-pin (37 pass).
