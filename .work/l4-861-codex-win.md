# l4-861-codex-win (#861, judge ruling on #832, comment 17561)

## Goal
1. Codex probe on Windows sets CODEX_HOME to its throwaway home (win32 only, probe only); isolation check unchanged.
2. `secret_auth_storage` allowed on Windows: `features.win32.txt` overrides, FEATURE_POLICY_WIN32; pin check and `codex:pin` per OS.

## Status
Implemented, reviewed (Opus), fixed; Linux verification green. Windows run owed.

## Next step (Windows, shared PC; TEMP in the user profile)
- `pnpm codex:pin --check` (expects no drift; if `features.win32.txt` stage differs from `stable`, run `pnpm codex:pin` there and commit only `features.win32.txt`)
- `pnpm exec vitest run apps/finisherd/test/agent-codex-win-home.test.ts apps/finisherd/test/agent-codex-probe.test.ts` (`real_binary_passes_predicate` runs the real Codex probe: expect `initialize.codexHome` to match `tmp\home\.codex` or its resolved/`\\?\`-less spelling; if it still refuses, read the `codexHome` it answered)
- `pnpm exec vitest run apps/finisherd/test/agent-codex-launch.test.ts apps/finisherd/test/agent-codex-detect.test.ts` and `node --test scripts/codex-pin.test.mjs`

## Blockers/questions
None. Not landed; no PR.

## Last verification (Linux)
vitest 7 codex files + 6 sandbox files green; tsc finisherd clean; `node scripts/gates.mjs --fast` 33 passed; `check-test-waits` ok; `node --test scripts/codex-pin.test.mjs` 21/21.
