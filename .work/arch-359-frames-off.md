# arch-359-frames-off

Goal: #359, `agents.frames` (server `send`, per-project `projects.<id>`; default on, fail closed) withholds rendered frames from the model provider.
Blockers/questions: none. Report to owner: hand-edited key (no command/UI), fail-closed reading, CLI gap until #365.
Status: implemented; Codex review x3 (blockers fixed: duplicate-case ids, one reading per step, known shortcut); third review no blockers.
Next step: finish rerun (cargo --no-fail-fast, pnpm test, gates), then land.
Last verification: first full run: gates 42/42, e2e pass (13 PASS); fin-workers pipeline_memory_bounded RSS flake under load (no Rust change here); pnpm test then had the new test before its fix.
