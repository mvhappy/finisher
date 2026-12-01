# l4-861-codex-win (#861, judge ruling on #832, comment 17561)

## Goal
1. Codex probe on Windows sets CODEX_HOME to its throwaway home (win32 only, probe only); isolation check unchanged.
2. `secret_auth_storage` allowed on Windows: per-OS pinned features (`features.win32.txt` overrides), FEATURE_POLICY_WIN32, pin check/`codex:pin` per OS.

## Status
Implemented both items + spec sentences + tests (scripts/codex-pin.test.mjs passes). Awaiting vitest (apps/finisherd/test/agent-codex-win-home.test.ts + neighbours), gates, review.

## Next step
Run vitest/gates, Opus review, fix findings, push.

## Blockers/questions
None.

## Last verification
None yet.
