# fu-810-glass-capture

Goal: #810 (6F Task 24) glass rows on the macOS host: §14 compensated |offset| p95 <= 16 ms with
ScreenCaptureKit, and the macOS display constant re-measured. This branch builds the tool.

Status:
- Built: capture tool (av-capture/GlassCapture.swift), analysis (glass.ts, tested), run folder
  and rows (glass-run.ts), spec (specs/glass.spec.ts, skipped unless FIN_GLASS=1 on macOS),
  one command (pnpm --filter @finisher/preview glass), README procedure.
- Smoke on the tool only (plain page, not the player): video, audio and markers captured.
- Review fixes in (run-risk: page.json kept on failure, abort when the tool dies, no emulated
  viewport, 60 s cover wait, drift row, clock check, half-refresh interval, title contains).
- Not run: the spec end to end with the player (session locked at the fix; --prepare running).

Next step:
- Before the owner's slot: pnpm --filter @finisher/preview glass -- --prepare (builds).
- Owner present: pnpm --filter @finisher/preview glass (then -- --shell electron if wanted).
- Record the rows in the 6F spec §30 and, from displayConstantMeasuredMs, display-constants.ts.

Blockers/questions:
- Owner at the Mac for the run (unlocked, display awake, idle, no other sound).
- Which constant goes in display-constants.ts: the README says the measured one, not the centred.

Last verification: harness and package tsc clean; vitest harness-glass.test.ts 20/20;
check-typecheck, check-file-size, check-strip-types, check-cloud-imports, check-test-secrets,
check-client-gates, check-js-licenses pass; glass spec lists and skips without FIN_GLASS.
