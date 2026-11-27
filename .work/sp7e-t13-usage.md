# sp7e-t13-usage — 7E Task 13: Codex usage, budgets, crash, resume, rollback (#835, lane l2)

## Goal
codex/usage.ts + rollback.ts, run_provider_turns (agent 0021), turnStarted.providerTurnId;
plan Step 1 tests in agent-codex-{budget,resume}.test.ts on fake-codex; unblock #828 (subscription basis).

## Status
- Code and tests written; judge rulings in the plan's Task 13 As-built note.
- Not yet run: native builds waiting on the heavy lock.

## Next step
- Build fin-node + fake-codex + fin, `pnpm regen` (PricingUnknown details), run new tests FAIL->PASS.
- tsc, cargo test -p fin-agent-fakes, gates, e2e, Opus review, land.

## Blockers/questions
- none

## Last verification
- contracts agent-events.test.ts: pass. finisherd tsc: only the regen-pending PricingUnknown error.
