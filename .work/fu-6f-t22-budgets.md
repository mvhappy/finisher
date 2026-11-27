# fu-6f-t22-budgets — 6F Task 22 (#805): latency and budget instrumentation

## Goal
Harness rows that measure and record (JSON test output) drops at the headless rAF, scrub latency,
quantum cost and the in-page A/V offset; §14 bounds gated only under FIN_STRICT_TIMING=1.

## Status
- Written: harness/{flash-beep.ts, budgets.ts, budget-rows.ts, av-capture/README.md},
  specs/{budgets.spec.ts, av-sync.spec.ts}; harness.ts namespace not wired yet (failing-first run).

## Next step
- Failing run, wire `budgets` into harness.ts, run `harness budgets av-sync`, set CI bounds from
  measured numbers, As-built note under Task 22, commit, push.

## Blockers/questions
- none

## Last verification
- tsc -p packages/preview/tsconfig.harness.json: fails only on the missing `budgets` namespace.
