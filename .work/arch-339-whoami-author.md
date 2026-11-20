# arch-339-whoami-author

Goal: #339, fin learns its stamped author from auth.whoami and refuses another author's keyed record (owner decision (a)).
Status: review fixes in (rustfmt, strict whoami answer, testable cache, plugin command author test); re-review next.
Next step: Codex review, full set, landing.
Blockers/questions: none.
Last verification: 2026-11-20 fmt check, cargo test -p fin, clippy -p fin, vitest plugins-commands-server + stamped-author + agent-credentials, typecheck: all pass.
