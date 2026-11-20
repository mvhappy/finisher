# arch-359-frames-off

Goal: #359, `agents.frames` (server `send`, per-project `projects.<id>`; default on, fail closed) withholds rendered frames from the model provider.
Status: built-in loop + setting implemented, specs recorded; CLI providers deferred to #365 (sp7d-t20 not landed).
Next step: full verification set, Codex review, land.
Blockers/questions: none. Report to owner: hand-edited key (no command/UI), fail-closed reading, CLI gap until #365.
Last verification: vitest agent-builtin-images (34 ok), agent-frames-setting + agent-settings (21 ok); tsc -p apps/finisherd clean.
