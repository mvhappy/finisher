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

## Linux (worker2, re-check 4): fin-sandbox 213 passed/0 failed/2 ignored (FIN_REQUIRE_LANDLOCK=1); confined agent-sandbox-toolchain 7/7.

## Last verification (2026-11-29, macOS 27, M4; re-check 3 head, load 33-51)
- fin-sandbox 167; sandbox:suite agent 55/0/11/25/0, hook 22/0/1/11/0, worker 21/0/1/13/0, plugin 21/0/2/12/0.
- 183 files FIN_REQUIRE_SANDBOX=1: 4204 passed, 3 failed (adopt-roots format; claude/codex detect timing under load).
- e2e claude (launcher, manual+auto), sandbox: pass. #868 fixed here (coordinator closes after landing).
