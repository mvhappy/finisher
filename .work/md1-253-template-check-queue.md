# md1-253-template-check-queue

## Goal
#253: look-started template checks run one at a time per server (look-check-queue.ts), so N
unchecked templates no longer mean N jobs and N stage copies at once; pin the engine's
BLAKE3 dedupe of a gate check and a look check on the same bytes. SVG side untouched.

## Status
- Done, unmerged: look-check-queue.ts, ensure through it, tests in template-check.test.ts.

## Next step
- Coordinator review, then merge into sp4c-edit-breadth.

## Blockers/questions
- SVG checks (svg-check.ts) can adopt makeLookCheckQueue; owned by another stream.

## Last verification
- vitest: template-check (36/36), template-check-deadline, budgets, asset-place, media-look-kind (31/31) pass.
- tsc -p apps/finisherd: clean. gates: 49/50; cargo deny fails on RUSTSEC-2026-0592 (url, #504), pre-existing.
