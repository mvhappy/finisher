# sp7e-t13-usage — 7E Task 13: Codex usage, budgets, crash, resume, rollback (#835, lane l2)

## Goal
codex/usage.ts + rollback.ts, run_provider_turns (agent 0021), turnStarted.providerTurnId;
plan Step 1 tests in agent-codex-{budget,resume}.test.ts on fake-codex; unblock #828 (subscription basis).

## Status
- Built, tested, Opus-reviewed (findings 1-3 fixed, 4 an accepted residual in the As-built note).
- Merged integration bf5a28557; regen no diff, tsc, 78/78 codex/store tests, gates 58/58 green.
- e2e: 21/23 scenarios pass; library (a.mov never probed) and workspace (fake harness turn
  wrote no results) fail; both outside this diff; checking them on pure integration.

## Next step
- If library/workspace fail on integration too: land (merge commit, Task: #835, tasks done 835).
- Gitea unreachable (DNS) since the last run: push and land once it resolves.

## Blockers/questions
- git.home.olhapi.com does not resolve from this host.

## Last verification
- vitest (repo root) agent-codex-{budget,resume,session}, agent-store: 78 passed.
- gates: all passed. e2e per scenario: library=1 workspace=1, the rest 0.
