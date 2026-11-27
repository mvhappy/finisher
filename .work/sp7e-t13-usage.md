# sp7e-t13-usage — 7E Task 13: Codex usage, budgets, crash, resume, rollback (#835, lane l2)

## Goal
codex/usage.ts + rollback.ts, run_provider_turns (agent 0021), turnStarted.providerTurnId;
plan Step 1 tests in agent-codex-{budget,resume}.test.ts on fake-codex; unblock #828 (subscription basis).

## Status
- Done: all code, both test files, fake-codex `revertFails` count (+ Rust test), regen (PricingUnknown
  details), plan Task 13 As-built note with the judge's rulings (Q1-Q7), boxes ticked.
- Left: run the tests green, then checks, Opus review, land.

## Next step
- Run vitest FROM THE REPO ROOT (root config builds the test-hooks binding; from apps/finisherd
  Codex is undetected -> HARNESS_UNKNOWN): `pnpm exec vitest run apps/finisherd/test/agent-codex-budget.test.ts`
  then agent-codex-resume, agent-codex-{session,map,auto}, agent-store, agent-claude-resume
  (crash child now takes FIN_CRASH_HARNESS), the formatVersion-21 tests (agent-trust/adopt/
  remember-lift/eval-tag), contracts agent-events.
- Then: finisherd tsc, `cargo test -p fin-agent-fakes`, `pnpm regen` (no diff), gates, e2e (plan says
  `pnpm e2e`), Opus review on `git diff home/sp4c-edit-breadth...HEAD`, land (renumber 0021 if taken).

## Blockers/questions
- none

## Last verification
- contracts agent-events.test.ts: pass. budget "usage memory" unit tests: 7 pass (FAIL before the module).
- finisherd tsc: clean but the PricingUnknown error, fixed by the regen now committed (not re-run).
- Runtime/fake tests: not yet run with the root config (first run, from apps/finisherd, was invalid).
