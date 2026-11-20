# arch-351-matte-dedupe

Goal: #351, the matte encode job's dedupe key holds the key's whole scope (D3).
Status: reviewed (Codex twice, no blockers), full set run; landing.
Next step: land.
Blockers/questions: none.
Last verification: 2026-11-20 full set: gates 42/42, e2e pass, clippy clean, pnpm test 5429 pass (agent-codex-probe needed the fake-codex build: 23/23 on rerun), cargo test one known #348 flake; after merging integration: matte tests 43/43, typecheck, gates 42/42.
