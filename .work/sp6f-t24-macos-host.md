# sp6f-t24-macos-host

Goal: 6F Task 24 (#810): the macOS arm64 host rows of the preview plan, every number recorded in the spec (§30).
Status: rows run and recorded on an Apple M4 Mac; base merged (§29 reconciled with §30); lane E's review findings fixed; awaiting owner review.
Next step: the glass rows (ScreenCaptureKit A/V latency, the macOS display constant) on an unlocked Mac with its display awake; write the SCK capture tool for them.
Blockers/questions: glass rows and the display constant need the owner at the Mac (unlocked, display on) and the SCK tool; 8 GB M1 rows owed: no host; §14's playback scene and composite GPU time wait on a compositor-provider budget row (and the provider drawing captions and checked SVGs).
Last verification: 2026-11-28 04:10 CET after the review fixes: smoke, h264, player in 3 shells (32 passed, 1 skipped; FIN_REQUIRE_BROWSER_GPU=1 FIN_REQUIRE_HW_DECODE=1); preview unit tests 349/349; whole harness 136/5/0 at 03:20 (§30.2).
