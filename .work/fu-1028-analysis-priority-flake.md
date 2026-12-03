# fu-1028-analysis-priority-flake

## Goal
#1028 — analysis-stage tests hold the caught analysis on a test-released gate, not a timed sleep.

## Status
- Ready for re-review; pushed to `fu-1028-analysis-priority-flake`, not submitted to land.

## Next step
- Re-review and land.

## Blockers/questions
- None.

## Last verification
- `FIN_STRICT_TIMING=1` `apps/finisherd/test/analysis-stage.test.ts` 10×: 10/10 passed (34/34 tests each, including the watcher-failure tests).
- `pnpm gates`: 65/65 passed (1 cached green at this state: `check-rust-fmt.mjs`).
