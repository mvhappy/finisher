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
- Coordinator: a short glass re-confirm of the worker-timed send-ahead (30/60 fps, both
  shells; `glassRafsBusyFraction`, `glassCanvasEarlyShare`); record it in spec 6 §30.7.

## Blockers/questions
- None.

## Last verification
- See the branch head's commit message.
