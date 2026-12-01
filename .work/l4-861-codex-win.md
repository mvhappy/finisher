# l4-861-codex-win (#861, judge ruling on #832, comment 17561)

## Goal
1. Codex probe on Windows sets CODEX_HOME to its throwaway home (win32 only, probe only); isolation check unchanged. DONE, Windows-verified by p3b (no codexHome complaint).
2. `secret_auth_storage` per-OS (`features.win32.txt`, FEATURE_POLICY_WIN32). DONE, `codex:pin --check` passes on Windows.
3. Windows sandbox in the probe (new, ruling pending): auto mode asks workspace-write; Codex's Windows build answers readOnly.

## Status
Linux green. Probe now refuses with `PROVIDER_VERSION {missing: "windowsSandbox"}` (probe-check.ts `windowsSandboxRefusal`); the Windows probe test accepts that for `auto` only.

## Judge ruling needed (windows sandbox)
Verified in the pinned 0.167.0 binary: config `windows.sandbox` = elevated|unelevated|mxc (`[windows]`), `windowsSandbox/readiness` (ready|notConfigured|updateRequired) and `windowsSandbox/setupStart` persist the setup in the Codex home; the old feature flags are `removed`. A throwaway home never has the setup. Options: (a) probe on Windows accepts readOnly for auto (real instances still refuse, on the user's own home); (b) set `-c windows.sandbox="unelevated"` on win32 if the experiment below shows workspace-write; (c) keep the refusal (probe never passes auto on Windows).

## Next step (Windows, p3b)
- `node scripts/dev/codex-win-sandbox.mjs <codex.exe>` then again with `-c windows.sandbox=\"unelevated\"`: paste the readiness and `thread sandbox` lines.
- `pnpm exec vitest run apps/finisherd/test/agent-codex-probe.test.ts apps/finisherd/test/agent-codex-detect.test.ts apps/finisherd/test/agent-codex-win-home.test.ts`

## Last verification (Linux)
vitest 8 codex files 144 passed; tsc finisherd clean; gates --fast 33 passed; check-test-waits ok; codex-pin.test.mjs 21/21.
