# fu-831-codex-host

Goal: Codex sessions get their tools: the code-mode host from the user's own Codex install, never shipped (#831, owner 2026-11-30).
Base: home/fu-874-followups (lane c's #874; lands first), merged at 8834d4c5a; home/sp4c-edit-breadth merged at 5914fcafa.

## Status
- Launch forces code_mode_host/code_mode_interrupt on for command roles; detection refuses a missing, untrusted or mismatched host (codex/host.ts); spec 7 §4.6 entry.
- Codex review of 3bd3cfb15 (FIX), four blockers fixed: d91955514 (manifest always a file root; Windows launcher refuses a manifest), c5bd4ebeb (concurrent detections return the flight's host), b68153592 (launch recomputes the host's package), ea6c50f49 (whole-semver manifest version; a Windows manifest Codex rejects is a mismatch). Hard links outside the denied home stay accepted (Opus judge: nlink==1 not required; mise's manifest has 2).
- Opus re-check of ba7e5b1c6 (Codex out of quota): FIX, one new blocker fixed in the head commit (Landlock accepts a file root inside an emitted folder root, npm's vendor/<triple> manifest).
- Optional item not done: the simulated-Windows probe test still asserts `spawnEnv` alone.

## Next step
- Codex re-review of the head; then merge lane c's final #874 head, full gates, submit after #874 lands.
- Before O10 lifts: a one-file Windows ACL grant by handle (the manifest is refused under the launcher there until then).

## Blockers/questions
- Full gates fail check-test-waits: agent-codex-detect.test.ts 5 waits against 4 (lane c's #874 commit 1e40f932c; lane c fixes it).
- Not runnable on Linux: macOS Seatbelt and Windows ACL tests.

## Last verification
- pc-worker, 2026-12-03: cargo fmt --check; clippy -D warnings Linux and x86_64-pc-windows-gnu; cargo test -p fin-sandbox (all suites incl. linux_landlock 14/14); vitest (agent-codex-, agent-sandbox, agent-claude-detect, agent-cli-trust, agent-trust, agent-cli-home): 32 files, 665 passed, 5 skipped.
- Run vitest from the repo root: from apps/finisherd the root vitest.config.ts is not loaded (no test-hooks addon, so the fake harness is HARNESS_UNKNOWN; 5 s default timeout fails the execpolicy differential).
