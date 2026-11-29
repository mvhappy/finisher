# fu-810-glass-capture

Goal: #810 (6F Task 24) glass rows on the macOS host: §14 compensated |offset| p95 <= 16 ms with
ScreenCaptureKit, and the macOS display constant re-measured.

Status:
- Tool, analysis, spec and one command built and reviewed; owner-present run done 2026-11-29
  (Chromium, 20 runs): compensated p95 24.6 ms (fails 16), constant -0.536 ms. Recorded in
  spec 6 §30.7; display-constants.ts macOS row now -0.54 ms.
- The fail is a deterministic one-refresh slip of two consecutive flashes per run, reproduced
  in test/server-frames-flash.test.ts: the server-frames provider's 4-frame-apart prefetch
  (stale first flash frame). Fix owed in the provider, not this branch.
- The one-refresh baseline (uncompensated median -17.59 ms) is unexplained; owed in spec §30.7.
- The glass run rebuilds fin-node and the wasm unless their stamp names this tree (git key).

Next step:
- Owner/coordinator: whether the prefetch fix and the baseline become issues (outside this diff).
- Electron glass rows owed; a rerun after the slip is fixed.

Blockers/questions:
- None in the branch.

Last verification: tsc (harness and package configs) clean; vitest harness-glass,
server-frames-flash and scheduler test files pass; node scripts/gates.mjs passes on the tip.
