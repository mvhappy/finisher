# fu-810-canvas-lag

## Goal
#810, spec 6 §30.7: account for the glass's one-refresh baseline and fix the player's part (the
render worker's canvas reaches the composite a refresh after the DOM probe on macOS).

## Status
- Scheduler adds `canvasLagRefreshes` × nominal refresh (macOS 1, elsewhere 0); harness rows
  `glassLightVsAimMs`, `glassLightVsDueMs`, `glassSoundVsHeardMs`; page.json keeps beep times.

## Next step
- Owner: one macOS glass capture to confirm (predicted L − D ≈ −13.3 ms, S − H ≈ −12.7 ms,
  uncompensated median ≈ +0.6 ± 2 ms, compensated p95 8–12 ms); record it in §30.7.

## Blockers/questions
- Confirmation capture needs the owner at the Mac.

## Last verification
- 226388d37: vitest packages/preview 460 passed/6 skipped; tsc both configs clean; gates 61/61;
  land-check (5caeb6a35..226388d37) passed in 18m42s.
