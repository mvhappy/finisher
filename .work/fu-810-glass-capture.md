# fu-810-glass-capture

Goal: #810 (6F Task 24) glass rows on the macOS host: §14 compensated |offset| p95 <= 16 ms with
ScreenCaptureKit, and the macOS display constant re-measured.

Status:
- Tool, analysis, spec and one command built and reviewed; owner-present run 2026-11-29
  (Chromium, 20 runs): compensated p95 24.6 ms (fails 16), constant -0.536 ms; recorded in
  spec 6 §30.7; display-constants.ts macOS row is -0.54 ms.
- The fail was the server-frames provider's every-4th-frame prefetch; fixed in server-frames.ts
  (consecutive frames, a batch kept ahead, a 10 ms bounded wait, one ask per batch).
- Frame capability tokens: own budget (120, 10 s, single-use, always new); media.url
  idempotent for ordinary tokens (§7.3).
- Slow servers: batches lead the playhead by the measured answer time (Linux av-sync regression).
- The one-refresh baseline (uncompensated median -17.59 ms) is unexplained; owed in §30.7.

Next step:
- Owner: a glass rerun after both fixes (pnpm --filter @finisher/preview glass), then Electron.
- Owed (spec 6 §7.3): server-rendered frames as a stream on the connection, a design for later.
- Coordinator: rerun the headless Linux harness (av-sync) on this tip.

Blockers/questions:
- None in the branch.

Last verification: tsc (preview both, finisherd); the touched finisherd test files from the
root; vitest over packages/preview tests; gates.mjs on the tip.
