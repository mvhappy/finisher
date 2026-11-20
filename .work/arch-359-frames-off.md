# arch-359-frames-off

Goal: #359, `agents.frames` (server `send`, per-project `projects.<id>`; default on, fail closed) withholds rendered frames from the model provider.
Blockers/questions: none. Report to owner: hand-edited key (no command/UI), fail-closed reading, CLI gap until #365.
Status: implemented; Codex review x3 (blockers fixed: duplicate-case ids, one reading per step, known shortcut); third review no blockers.
Next step: land.
Last verification: cargo test --workspace --no-fail-fast ok (606 binaries); pnpm test 5622 ok; gates 42/42; e2e pass (earlier run, before test-only and loop-step fixes).
