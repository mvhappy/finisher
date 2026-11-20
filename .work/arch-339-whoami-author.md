# arch-339-whoami-author

Goal: #339, fin learns its stamped author from auth.whoami and refuses another author's keyed record (owner decision (a)).
Status: built; fin unit + agent_session + finisherd tests pass; MCP integration test fixed (own key on a branch: main is protected), re-running.
Next step: Codex review, full set, landing.
Blockers/questions: none.
Last verification: 2026-11-20 typecheck clean; vitest stamped-author, agent-credentials, chain 54/54; cargo test -p fin all but the MCP case (fixed since); clippy -p fin clean.
