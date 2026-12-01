# l4-861-codex-win (#861, judge rulings on #832: comment 17561 and ruling (a))

## Goal
1. Probe `CODEX_HOME` on Windows, 2. `secret_auth_storage` per OS (both Windows-verified by p3b).
3. Windows sandbox, ruling (a): only the probe passes `-c windows.sandbox="unelevated"` on win32; real sessions unchanged.

## Status
Done on Linux. Probe argv gets the override (`PROBE_WINDOWS_SANDBOX`, launch.ts, host+win32 only); the probe stays strict: readOnly -> `PROVIDER_VERSION {missing: "windowsSandboxSetup"}`. A real thread answered readOnly for workspace-write -> `{missing: "windowsSandbox"}` (fix: /setup-default-sandbox). Both refusals only fire for a win32 workspace-write request answered readOnly with networkAccess not true; any other answer stays `{missing: "sandbox"}` (no per-OS test change needed). Fake codex knows `windows.sandbox`. Measured on 0.167.0, limited logon: tied to the pin.

## Next step (Windows, p3b)
- `pnpm exec vitest run apps/finisherd/test/agent-codex-probe.test.ts apps/finisherd/test/agent-codex-detect.test.ts apps/finisherd/test/agent-codex-win-home.test.ts`; `real_binary_passes_predicate` now expects BOTH modes to pass on Windows.
- `cargo test -p fin-agent-fakes --test fake_codex_config`
- Confirm nothing is left outside the probe's throwaway home and workspace after the real-binary test: no ACL changes on real directories (`icacls` on the user profile, TEMP and the workspace root before and after), no `.sandbox` folders or `windows-sandbox.log` outside the host dir.

## Blockers/questions
None. Not landed; no PR.

## Last verification (Linux)
vitest 8 codex files 146 passed; fake_codex_config 8/8 + fmt; tsc finisherd clean; gates --fast; check-test-waits.
