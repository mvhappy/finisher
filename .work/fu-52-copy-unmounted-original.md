# fu-52-copy-unmounted-original

Goal: #52: a copy opened while the original's share or drive is unmounted is refused
(PROJECT_ORIGINAL_UNREACHABLE naming the mount), never taken for a move.
Status: built; `projectMount` recorded beside `projectDir`; spec 4 §3.7 updated.
Next step: review and merge; then close #52 citing the merge commit.
Blockers/questions: none.
Last verification: cargo test -p fin-store (1275 pass); pnpm gates (57 passed); no vitest names the error.
