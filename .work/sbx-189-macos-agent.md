# sbx-189-macos-agent

## Goal
#189: the macOS `agent` row of `fin_sandbox::status::READY`, validated and filled (owner 2026-11-28).

## Status
- Row filled; O11's macOS lists built; Codex probe cache keyed by sandbox mode.
- Stacked on fix-845-proof-socket-path (#845, in the land queue): land that first.

## Next step
- Lane coordinator: review, then land queue (after #845's branch).
- Then sbx-189-macos-worker from integration.

## Blockers/questions
- Owner: confirm ~/.config/mise by *.toml file + conf.d (review S1, re-check B1) amending the 2026-11-26 "whole".
- O5 Bash deny rules: answered (owner, #189 c12720), built on sbx-189-claude-bash-deny (in review); #189 stays open after this branch.
- l4: remove WINDOWS_PENDING in agent-session-keys.test.ts with its Windows tree.
- Owner: O5 Claude Code (default home) Bash on Linux/macOS has no server-data read denial in Claude Code's own sandbox (spec 7 §25.4); option: write `Read(//<server-data>/**)` deny rules.

## Last verification (2026-11-28, macOS 27, M4; re-check fixes)
- Re-check: fin-sandbox 161; 183 files 4195 passed, 7 failed (all fail without the branch too); sandbox:suite agent 55/0/11/25/0; mise which/env/config ls ok confined on macOS (Linux: unit test only).
- After review fixes: fin-sandbox 161 passed; 183-file agent set 4196 passed, 6 failed outside the row; gates 59/59.
- cargo test -p fin-sandbox --features test-hooks: 159 passed.
- pnpm sandbox:suite: agent 55/0/11/25/0, hook 22/0/1/11/0, worker 21/0/1/13/0, plugin 21/0/2/12/0.
- FIN_REQUIRE_SANDBOX=1 vitest agent|hook|sandbox|claude|codex (182 files): 4195 passed, 5 failed outside the row.
- agent-session-keys.test.ts (from l4 fd4a5434e), FIN_REQUIRE_SANDBOX=1: 2 passed.
- FIN_REQUIRE_SANDBOX=1 e2e claude (launcher, manual+auto), hooks, sandbox: pass.
- clippy -p fin-sandbox -D warnings, fmt, finisherd tsc: clean.
