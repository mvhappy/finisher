# fu-76-keychain-prompt

Goal: a keychain call past its deadline on macOS (most likely a Keychain dialog) says `keychainPrompt` with a fix to answer a dialog or retry, not `keychainAbsent` (#76).
Status: fix, review fixes (rounds 1-3: hedged texts, what FIN_SECRETS=keychain really does, reasons on every identity refusal), tests and spec committed; not merged.
Next step: the real-Mac run (a Keychain dialog showing) is owed; then merge into sp4c-edit-breadth and close #76.
Blockers/questions: a macOS timeout cannot be told from a slow or hung securityd; no GUI-session check (SessionGetInfo needs FFI). No real Keychain dialog was triggered.
Last verification: cargo test -p fin-node --test vault 15 pass; vitest apps/finisherd/test/vault.test.ts 15 pass; pnpm gates pass.
