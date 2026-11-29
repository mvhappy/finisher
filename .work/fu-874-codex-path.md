# fu-874-codex-path

Goal: #874 owner decisions A (user's codex on PATH + drift policy) and B (CLI homes from the login shell + agents.<cli>.home), plus the review blockers on 014e68664 (trust check, launch the probed realpath, Windows .com/.exe, sign-in lines from the server + fresh drops the login-PATH cache).

Status:
- Done (untested yet): shared locator agent/cli/locate.ts (trust check, .exe first, identity, invalidateCliSearch refreshers); claude/locate.ts wraps it; ClaudeDetection carries real+identity; claude adapter launches checkProbed(real).
- Done (untested yet): codex/locate.ts (user's codex, npm launcher -> native mapping, fallbacks); pin.ts is the drift reference + devCodexBinary (FIN_CODEX_BIN); probe.ts takes the detected version.
- Tests written (not yet run): agent-claude-detect (trust, .com/.exe, ~user, identity), agent-claude-session (binaryChanged).
- Broken until finished: codex detect.ts/launch.ts/adapter.ts still import codexBinary (removed) -> typecheck fails; codex/install.ts (codexInstallRead) not written.

Next step:
- codex/install.ts, codex detect.ts drift policy (same/newer+notice/older or bad handshake refused), launch.ts version + binary, adapter notice + checkProbed, wiring codexSearch.
- Tests: codex detect (PATH/fallback/setting/not found, 3 drift cases), pin, adapter identity.
- B: login-path.ts captures CLAUDE_CONFIG_DIR/CODEX_HOME; settings agents.*.home; cli-home-core precedence; sandbox.ts uses it; guard test.
- Item 4: ProviderInfo.path for persons; console signin asks the server; loginPathResolver.refresh on fresh.
- Spec 7 + README; merge integration, gates at merged tip.

Blockers/questions: none.
Last verification: none yet (fin-node test build running; pnpm install done).
