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
- Owner: glass at 60 fps content on macOS with the send-ahead hold
  (`pnpm --filter @finisher/preview glass -- --shell chromium --fps 60`, then electron):
  `glassFramesSkippedFraction` and `glassCanvasEarlyShare` (expect 0); record in spec 6 §30.7.

## Blockers/questions
- The 60 fps capture needs the owner at the Mac.

## Last verification
- See the branch head's commit message.
