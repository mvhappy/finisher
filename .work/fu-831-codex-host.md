# fu-831-codex-host

Goal: Codex sessions get their tools: the code-mode host from the user's own Codex install, never shipped (#831, owner 2026-11-30).
Base: home/sp4c-edit-breadth (lane c's #874 landed there), last merged at 60e0fd121.

## Status
- Launch forces code_mode_host/code_mode_interrupt on for command roles; detection refuses a missing, untrusted or mismatched host (codex/host.ts); spec 7 §4.6 entry.
- Codex review of 3bd3cfb15 (FIX), four blockers fixed: d91955514 (manifest always a file root; Windows launcher refuses a manifest), c5bd4ebeb (concurrent detections return the flight's host), b68153592 (launch recomputes the host's package), ea6c50f49 (whole-semver manifest version; a Windows manifest Codex rejects is a mismatch). Hard links outside the denied home stay accepted (Opus judge: nlink==1 not required; mise's manifest has 2).
- Codex review of 3bd3cfb15..ed5b71bb3: both blockers fixed in f0c9d65e9 (distinct rejection fixtures; any codex-package.json entry Codex's resolver tests, a dangling link too, that gave no package is a mismatch on every OS, at detection and launch) plus the optional Windows launch-recheck test.
- Codex review of 60e0fd121..be8ea51ba (FIX): both blockers fixed (host placement uses manifestCandidates, so a flat manifest beside a host in `bin` is its package; WinGet's layoutVersion read as Codex's serde_json: only the integer token 1, plus UTF-8/BOM/surrogate/depth rejections).
- Codex review of be8ea51ba..88067b937 (FIX): both blockers fixed by a three-valued WinGet manifest verdict (accepted / rejected / uncertain; uncertain refuses: codeModeHostMismatch at detection, binaryChanged at launch).
- Codex review of 88067b937..68bbd246b (FIX): both blockers fixed (the manifest reader caps at 1 MiB and is uncertain on every read failure Codex need not share, EACCES/EPERM included; the exec's child-home resolution is judged whole: uncertain or another package is binaryChanged).
- Codex review of 68bbd246b..05ec2424a (FIX): the blocker fixed: the recheck reads its evidence once per resolution (`launchEvidence`, the resolver reporting every manifest's verdict) and the child-home reading must equal the first, compared whole (another host path alone is codeModeHostHome, anything else binaryChanged).
- Codex review of 05ec2424a..885798e61 (FIX): the blocker fixed: one reading opens each manifest once (`oneReading`, `HostFs.open`): verdict, kind, identity and release from one descriptor; a file whose identity moved by the reading's end is `binaryChanged`; detection's release check uses the bytes the resolver judged. Spec 7 §4.6 states the accepted limit (a rewrite after the reading's final reads). A root manifest beside no `bin` is `untested` (still refused).
- Codex review of 885798e61..1ae037831 (FIX): only concurrent-writer races; owner 2026-12-04 chose stable-state parity (spec 7 §4.6: concurrent modification of the install is out of scope, race checks are defence in depth).
- Codex review of d13a71c26 (FIX), three blockers: (1) the resolver canonicalises the binary with the OS realpath, so WinGet's entrypoint is compared with the on-disk name; (2) a host reached through a link is refused `codeModeHostLinked` at detection (namespace restore not taken, spec 7 §4.6); (3) a provisioned macOS package's `bin/codex` launcher maps to `CodexCLI.app/Contents/MacOS/codex`. WinGet installs get `winget upgrade OpenAI.Codex`.
- Optional item not done: the simulated-Windows probe test still asserts `spawnEnv` alone.

## Next step
- Presubmit of b7e5ecb4f FAILED (log ~/.local/state/land/presubmit-fu-831-codex-host.log): (1) fin-errors raised: CODEX_HOME and CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED in sandbox-env.ts read as codes: fixed (not_codes.txt), `cargo test -p fin-errors --test raised` passes; (2) agent-codex-probe real_binary_under_the_launcher: lane F's guard, fixed by the sp4c merge aa6f7f83e; (3) OPEN: acl-broker.test.ts "no_cli_home_grant_reaches_the_broker_on_windows": simulates win32 with a POSIX tmp FIN_FAKE_HOME, which this branch's `fullyQualified` check in `resolveCliHome` (cli-home-core.ts:157) now refuses as relativeHome. Fix the test (a fully qualified Windows home the fake fs/realpath copes with), run it from the repo root with CARGO_TARGET_DIR=~/.cache/fin-targets/lane-b-831r2, then resubmit `land submit --lane b --task 831`.
- Before O10 lifts: a one-file Windows ACL grant by handle (the manifest is refused under the launcher there until then).

## Blockers/questions
- Not runnable on Linux: macOS Seatbelt and Windows ACL tests; the provisioned bundle's exec under Seatbelt (only the bundle binary is granted) is unverified.

## Last verification
- 2026-12-04 (e51cff141, d13a71c26 review fix): vitest from the root (agent-codex-, agent-sandbox, agent-cli-trust): 29 files, 600 passed, 5 skipped; cargo fmt --check; clippy -p fin-sandbox -D warnings Linux and x86_64-pc-windows-gnu; cargo test -p fin-sandbox; check-typecheck, check-file-size, check-commit-messages: pass.
- 2026-12-04 (885798e61 review fix): vitest from the root (agent-codex-, agent-sandbox, agent-cli-trust, agent-trust): 30 files, 613 passed, 5 skipped; agent-codex-host-reading's 3 tests fail on 885798e61's host*.ts (the review's rewrite passes the guard there); check-typecheck, check-file-size, check-test-waits: pass.
- pc-worker, 2026-12-03: cargo fmt --check; clippy -D warnings Linux and x86_64-pc-windows-gnu; cargo test -p fin-sandbox (all suites incl. linux_landlock 14/14); vitest (agent-codex-, agent-sandbox, agent-claude-detect, agent-cli-trust, agent-trust, agent-cli-home): 32 files, 665 passed, 5 skipped.
- Run vitest from the repo root: from apps/finisherd the root vitest.config.ts is not loaded (no test-hooks addon, so the fake harness is HARNESS_UNKNOWN; 5 s default timeout fails the execpolicy differential).
