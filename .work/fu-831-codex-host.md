# fu-831-codex-host

Goal: Codex sessions get their tools: the code-mode host from the user's own Codex install, never shipped (#831, owner 2026-11-30).
Base: home/sp4c-edit-breadth (lane c's #874 landed there), last merged at 60e0fd121.

## Status
- Launch forces code_mode_host/code_mode_interrupt on for command roles; detection refuses a missing, untrusted or mismatched host (codex/host.ts); spec 7 §4.6 entry.
- Codex review of 3bd3cfb15 (FIX), four blockers fixed: d91955514 (manifest always a file root; Windows launcher refuses a manifest), c5bd4ebeb (concurrent detections return the flight's host), b68153592 (launch recomputes the host's package), ea6c50f49 (whole-semver manifest version; a Windows manifest Codex rejects is a mismatch). Hard links outside the denied home stay accepted (Opus judge: nlink==1 not required; mise's manifest has 2).
- Codex review of 3bd3cfb15..ed5b71bb3: both blockers fixed in f0c9d65e9 (distinct rejection fixtures; any codex-package.json entry Codex's resolver tests, a dangling link too, that gave no package is a mismatch on every OS, at detection and launch) plus the optional Windows launch-recheck test.
- Optional item not done: the simulated-Windows probe test still asserts `spawnEnv` alone.

## Next step
- Codex re-review of the head; then full gates and submit.
- Before O10 lifts: a one-file Windows ACL grant by handle (the manifest is refused under the launcher there until then).

## Blockers/questions
- Not runnable on Linux: macOS Seatbelt and Windows ACL tests.

## Last verification
- 2026-12-04 (head f0c9d65e9 + handoff): vitest from the root (agent-codex-, agent-sandbox, agent-cli-trust, agent-trust): 29 files, 600 passed, 5 skipped; the 4 new evidence tests fail on 60e0fd121's host*.ts; check-typecheck, check-generated-types, cargo test -p fin-sandbox, cargo fmt --check, check-file-size, check-test-waits, check-registries: pass.
- pc-worker, 2026-12-03: cargo fmt --check; clippy -D warnings Linux and x86_64-pc-windows-gnu; cargo test -p fin-sandbox (all suites incl. linux_landlock 14/14); vitest (agent-codex-, agent-sandbox, agent-claude-detect, agent-cli-trust, agent-trust, agent-cli-home): 32 files, 665 passed, 5 skipped.
- Run vitest from the repo root: from apps/finisherd the root vitest.config.ts is not loaded (no test-hooks addon, so the fake harness is HARNESS_UNKNOWN; 5 s default timeout fails the execpolicy differential).
