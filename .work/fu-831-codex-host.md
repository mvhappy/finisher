# fu-831-codex-host

Goal: Codex sessions get their tools: the code-mode host from the user's own Codex install, never shipped (#831, owner 2026-11-30).
Base: home/fu-874-followups (lane c's #874; lands first), merged at 8834d4c5a; home/sp4c-edit-breadth merged at 5914fcafa.

## Status
- Launch forces code_mode_host/code_mode_interrupt on for command roles; detection refuses a missing, untrusted or mismatched host (codex/host.ts); spec 7 §4.6 entry.
- A standalone install's host in ~/.codex is a one-file hole (AgentInput `helper`) only where the launched codex's Codex looks for it (profile/codex_install.rs).
- A session is also granted the codex's package manifest (`packageManifest`): confined, Codex's resolver could not see it and fell back to a missing bin host.
- The host's release is its own file's package's (links followed); a host linked out of the package to no package is codeModeHostMismatch.
- The spawn's environment step is spawn-env.ts `spawnEnv`, tested for a simulated Windows host.

## Next step
- Opus re-check of fb9170507: LAND, no blockers; its two optional items fixed in c907b75d1.
- Merge lane c's final #874 head, full gates on pc-worker, submit after #874 lands.

## Blockers/questions
- Full gates fail check-test-waits: agent-codex-detect.test.ts 5 waits against 4 (lane c's #874 commit 1e40f932c; lane c fixes it).
- Unverified: full gates (pc-worker unit lane-b-831-verify on fb9170507; c907b75d1 unbuilt); the rewritten confined standalone test on Linux; Windows-only AgentInput literals unbuilt.

## Last verification
- Mac, f674cce2c's tree: cargo fmt; cargo clippy -p fin-sandbox -p fin-agent-fakes --all-targets -D warnings clean; cargo test -p fin-sandbox 196 pass; cargo check -p fin -p fin-node -p fin-agent-fakes --tests clean.
- Mac: tsc --noEmit clean; pnpm regen (core types gain packageManifest, committed); vitest from the root on agent-codex-*, agent-sandbox*, agent-cli-trust, agent-trust, agent-claude-detect: 29 files, 625 pass, 9 skipped (Linux/Windows/real-binary only); the confined standalone test ran under Seatbelt.
