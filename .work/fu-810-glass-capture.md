# fu-810-glass-capture

Goal: #810 (6F Task 24) glass rows on the macOS host: §14 compensated |offset| p95 <= 16 ms with
ScreenCaptureKit, and the macOS display constant re-measured.

Status:
- Tool, analysis, spec and one command built and reviewed; owner-present run done 2026-11-29
  (Chromium, 20 runs): compensated p95 24.6 ms (fails 16), constant -0.536 ms. Recorded in
  spec 6 §30.7; display-constants.ts macOS row now -0.54 ms.
- The fail is a deterministic one-refresh slip of events 3/4 or 6/7 per run; likely the
  server-frames provider's 4-frame-apart prefetch (stale first flash frame). Not proven:
  page.json now keeps flashDraws (stale/late per flash frame) for the next run.
- --prepare / the run rebuild fin-node and wasm when older than the Rust sources.

Next step:
- Owner/coordinator: whether the slip becomes an issue (player, outside this branch's diff).
- Electron glass rows owed; a rerun after the slip is fixed.

Blockers/questions:
- None in the branch.

Last verification: see the latest commit's message (tsc both configs, glass vitest, gates).
