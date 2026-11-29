# fu-860-compositor-scene

## Goal
#860 last part: measured captions in the compositor provider, composite GPU time
(timestamp queries), §14's scene as a compositor budget row, spec §14/§29/§30.5.

## Status
- Done: captions, GPU timing, scene row, spec; review round 1 fixed (blocker: the row
  fails when no composite is timed; captions set once and reported once, bounded font
  wait, all-slots-busy test, GpuTimes reset) and caption input caps (MEDIA_LIMIT
  captionInput) with quad placement in the Node parity run; re-check: caption font waits
  bounded (5 s paused, 250 ms playing) and cancelled by a newer draw or close, font fetch
  timeout, playback ticks in waiting/stalled draw as playing.
- COMPOSITOR_BY_DEFAULT left false (owner's call).

## Next step
- Lane b re-review; then land.

## Blockers/questions
- None.

## Last verification
- 2026-11-29, Apple M4: preview tests (410), tsc x4, fin-compositor and fin-wasm tests,
  node t0.mjs. Harness player.spec + scene.spec, 3 shells, NOT strict: 18 passed.
  scene.spec strict (FIN_STRICT_TIMING=1): Electron x2 pass; Chromium fails only
  rafDropFraction (0.0199 under load 44-51). Composite GPU p95 1.78-1.90 ms.
