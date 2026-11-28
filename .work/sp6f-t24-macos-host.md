# sp6f-t24-macos-host

Goal: 6F Task 24 (#810): the macOS arm64 host rows of the preview plan, every number recorded in the spec (§30).
Status: rows run and recorded on an Apple M4 Mac; six defects fixed in the branch (spec §30.1); awaiting owner review.
Next step: the glass rows (ScreenCaptureKit A/V latency, the macOS display constant) on an unlocked Mac with its display awake; write the SCK capture tool for them.
Blockers/questions: glass rows need the owner at the Mac (unlocked, display on); 8 GB M1 rows owed: no host.
Last verification: 2026-11-28 whole harness 136 passed / 5 skipped / 0 failed (3 shells, Metal); FIN_STRICT_TIMING=1 budgets av-sync twice (quantum 8-stretched and Chromium rAF fail §14, as recorded); preview unit tests 343/343.
