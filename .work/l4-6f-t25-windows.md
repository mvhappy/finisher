# l4-6f-t25-windows (6F Task 25, #811)

## Goal
Run plan Task 25's Windows 11 host rows on the RX 9070 XT desktop and record them in the 6F spec (as §30 does for macOS).

## Status
- Base: sp4c-edit-breadth + Task 24's branch (sp6f-t24-macos-host, in the land queue) merged in.
- Fixed: open-codecs Electron shell on Windows; --enable-gpu for headless Chromium on Windows; new audio clock host row.
- Hybrid-GPU row measured. Glass A/V rows owed: no monitor attached to the PC.

- Full harness run 1 (05:30-06:09 CET): 104 passed; failures being triaged (ingest, t1, smoke adapter, h264, sampling, skew s1, client-path, budgets drops, clock gate).

## Next step
- PC handed to p3b (#825, 60-90 min) at 06:10 CET; resume Windows runs only after p3b mails l4.
- Meanwhile: triage run 1's errors on worker1, fix, rerun; then FIN_STRICT_TIMING=1 budgets and av-sync; write the spec record.

## Blockers/questions
- Glass A/V rows and the -4.8 ms constant need a lit display at the PC (owner).

## Last verification
- node --test scripts/fetch-electron-ffmpeg.test.mjs, scripts/e2e/preview-lib.test.mjs: pass (local).
