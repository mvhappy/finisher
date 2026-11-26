# fu-76-keychain-prompt

Goal: a keychain call that waits on the macOS Keychain dialog says `keychainPrompt` with a fix to answer it, not `keychainAbsent` (#76).
Status: fix, tests and spec committed; not merged.
Next step: review, then merge into sp4c-edit-breadth and close #76.
Blockers/questions: a timeout counts as the dialog on macOS only (nothing else waits there); elsewhere it stays `keychainAbsent`. No real Keychain dialog was triggered.
Last verification: cargo test -p fin-node --test vault 15 pass; vitest apps/finisherd/test/vault.test.ts 15 pass; pnpm gates pass.
