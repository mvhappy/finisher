# fu-6f-t22-budgets — 6F Task 22 (#805): latency and budget instrumentation

## Goal
Harness rows that measure and record (JSON test output) drops at the headless rAF, scrub latency,
quantum cost and the in-page A/V offset; §14 bounds gated only under FIN_STRICT_TIMING=1.

## Status
- Review of c07c822ed fixed (B1 due-time screen time, B2 late-fraction gate, optional 1–7);
  integration merged; awaiting the coordinator's re-review; not merged into sp4c-edit-breadth.

## Next step
- Re-review; the coordinator lands it.

## Blockers/questions
- none

## Last verification
- 2026-11-27, after merging home/sp4c-edit-breadth and rebuilding dist/wasm: harness budgets av-sync
  15/15 (3 shells); pnpm --filter @finisher/preview test 206/206; tsc clean; gates 57/57.
