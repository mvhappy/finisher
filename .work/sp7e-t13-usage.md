# sp7e-t13-usage — 7E Task 13: Codex usage, budgets, crash, resume, rollback (#835, lane l2)

## Goal
codex/usage.ts + rollback.ts, run_provider_turns (agent 0021), turnStarted.providerTurnId;
plan Step 1 tests in agent-codex-{budget,resume}.test.ts on fake-codex; unblock #828 (subscription basis).

## Status
- Built, tested, Opus-reviewed (findings 1-3 fixed, 4 an accepted residual in the As-built note).
- Merged integration bf5a28557 locally; local commits NOT pushed (home DNS down).
- e2e: 21/23 scenarios pass; library (a.mov never probed) and workspace (fake-harness turn
  wrote no results) fail, both outside this diff; not yet checked on pure integration.

## Next step (on another machine; no heavy work on this VM)
- Push sp7e-t13-usage from this worktree once DNS is back (or fetch these commits elsewhere).
- Run `node scripts/e2e.mjs library workspace` on pure home/sp4c-edit-breadth: if they fail
  there too, land (merge commit, `Task: #835`, `tasks done 835`); else debug them here.
- Before landing: re-merge integration, renumber agent 0021 if taken, rerun what it touches.

## Blockers/questions
- git.home.olhapi.com does not resolve; owner: no heavy work on this host until told.

## Last verification (on bf5a28557 merged)
- vitest from the repo root: agent-codex-{budget,resume,session}, agent-store: 78 passed.
- regen no diff; finisherd tsc clean; cargo test -p fin-agent-fakes ok; gates: all passed.
- e2e per scenario: library=1 workspace=1, the other 21 pass.
