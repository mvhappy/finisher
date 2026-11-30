# fu-810-canvas-lag

## Goal
#810, spec 6 §30.7: account for the glass's one-refresh baseline and fix the player's part (the
render worker's canvas reaches the composite a refresh after the DOM probe on macOS).

## Status
- Scheduler adds `canvasLagRefreshes` × nominal refresh (macOS 1, elsewhere 0) and, on such a
  platform, holds each playing draw until just after the first vsync after rAF (`holdUntilMs`).
- Harness rows `glassLightVsCompositeMs`, `glassLightVsDueMs`, `glassSoundVsHeardMs`,
  `glassCanvasEarlyShare`; page.json keeps beep times and each draw's rAF and hold.

## Next step
- Owner: one macOS glass capture of the hold (predicted `glassCanvasEarlyShare` ≈ 0, compensated
  p95 7.6 / 7.2 ms, uncompensated median +2.1 / +1.9 ms); record it in spec 6 §30.7.

## Blockers/questions
- Confirmation capture needs the owner at the Mac.

## Last verification
- 33f38a980: vitest packages/preview 469 passed; tsc both configs clean; gates 61/61;
  land-check (5caeb6a35..33f38a980) passed in 1m41s.
