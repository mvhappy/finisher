# m1-agent-paths

Goal: macOS path-resolution test failures in the agent tests (#262, #265).
Status: both fixed (test-only); awaiting review, then landing.
Next step: Codex review, re-merge integration, targeted checks, land.
Blockers/questions: none.
Last verification: macOS, cargo test -p fin-agent-fakes (all pass); vitest agent-cli-identity, agent-cli-inventory, agent-cli-paths-codexo-2, agent-cli-paths-codexo-6, agent-sandbox-seams (171 pass, 2 skipped).
