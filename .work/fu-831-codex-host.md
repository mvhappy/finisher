# fu-831-codex-host

Goal: Codex sessions get their tools: the code-mode host from the user's own Codex install, never shipped (#831, owner 2026-11-30).
Base: home/fu-874-followups (lane c's #874; lands first), merged at 8834d4c5a; home/sp4c-edit-breadth merged at 5914fcafa.

## Status
- Launch forces code_mode_host/code_mode_interrupt on for command roles; detection refuses a missing, untrusted or mismatched host (codex/host.ts); spec 7 §4.6 entry.
- The binary's and the host's denied-grant refusals share install.ts deniedGrantHolding; the confined probe test's denied host is in ~/.ssh.
- The probe's CODEX_HOME is #831's sandbox-set throwaway home on every OS; #861's Windows-only probeSpawnEnv went at the sp4c merge (its spelling check stays as probeHomeSpellings).
- A standalone install's host in ~/.codex is granted as AgentInput `helper` through #874's one-file hole (profile/agent.rs; codexLaunchGuard `helper`).

## Next step
- Codex review (lane b), then land after #874.

## Blockers/questions
- Full gates fail check-test-waits: agent-codex-detect.test.ts has 5 wall-clock waits, 4 on the base (an earlier commit of this branch added one).
- Unverified: full gates past check-test-waits; tsc and the vitest set after 975860acf's last two test-only edits; macOS/Windows-only AgentInput literals (`helper: None`) unbuilt.

## Last verification
- worker1, 975860acf's tree: cargo fmt --check, pnpm regen (only AgentInput.helper changed), cargo clippy -p fin-sandbox --all-targets -D warnings, cargo test -p fin-sandbox (all pass, new install_tests included), cargo check -p fin-core: clean.
- Before the two test-only edits: vitest from the root on agent-codex-*, agent-sandbox*, agent-cli-trust, agent-trust, agent-claude-detect 626 pass, 5 skip, 1 fail (resolver returns `layout` too: now toMatchObject); tsc --noEmit 1 error (exactOptionalPropertyTypes in agent-codex-install.test.ts: fixed).
