# fu-831-codex-host

Goal: Codex sessions get their tools: the code-mode host from the user's own Codex install, never shipped (#831, owner 2026-11-30).
Base: home/fu-874-followups (lane c's #874; lands first), merged at 8834d4c5a; home/sp4c-edit-breadth merged at 5914fcafa.

## Status
- Launch forces code_mode_host/code_mode_interrupt on for command roles; detection refuses a missing, untrusted or mismatched host (codex/host.ts); spec 7 §4.6 entry.
- Codex review of fb9170507, three blockers fixed: 08c72743a (host admitted only where host-resolve.ts looks), 1a8528b91 (manifest only as packageManifest, at its own path, never a link's target), 2f89775b9 (release evidence fails closed, cross-package host refused, manifest rechecked at launch); 670789c8e splits the profile tests (file size); the head commit refuses a manifest in toolchains first and updates agent-codex-install.test.ts.
- Optional item not done: the simulated-Windows probe test still asserts `spawnEnv` alone (driving sandbox.ts's spawn as win32 needs startProcess/platform mocking).

## Next step
- Rerun agent-codex-install.test.ts and agent-codex-host* on pc-worker (see Blockers), then merge lane c's final #874 head, full gates, submit after #874 lands.

## Blockers/questions
- Unverified at the head: agent-codex-install.test.ts after its update (2 failures at 670789c8e+fix, expectations of the old rules) and the agent-codex-host* rerun; pc-worker's heavy queue held the rerun 2 h.
- Full gates fail check-test-waits: agent-codex-detect.test.ts 5 waits against 4 (lane c's #874 commit 1e40f932c; lane c fixes it).

## Last verification
- pc-worker, 670789c8e + the toolchains-order fix: cargo fmt --check clean; cargo clippy -p fin-sandbox --all-targets -D warnings clean; cargo test -p fin-sandbox all pass (lib 95); tsc --noEmit clean; check-file-size clean; vitest agent-codex-*, agent-sandbox*, agent-claude-detect, agent-cli-trust, agent-trust: 30 files, 633 pass, 5 skipped, 2 fail (agent-codex-install.test.ts, since updated, tsc clean, not rerun).
