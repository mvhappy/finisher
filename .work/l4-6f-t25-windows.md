# l4-6f-t25-windows (6F Task 25, #811)

## Goal
Run plan Task 25's Windows 11 host rows on the RX 9070 XT desktop and record them in the 6F spec (as §30 does for macOS).

## Status
- Base: sp4c-edit-breadth + Task 24's branch (sp6f-t24-macos-host, in the land queue) merged in.
- Fixed: open-codecs Electron shell on Windows; --enable-gpu for headless Chromium on Windows; new audio clock host row.
- Hybrid-GPU row measured. Glass A/V rows owed: no monitor attached to the PC.

## Next step
- Full harness in three shells, then FIN_STRICT_TIMING=1 budgets and av-sync, then write the spec record.

## Blockers/questions
- Glass A/V rows and the -4.8 ms constant need a lit display at the PC (owner).

## Last verification
- node --test scripts/fetch-electron-ffmpeg.test.mjs, scripts/e2e/preview-lib.test.mjs: pass (local).
