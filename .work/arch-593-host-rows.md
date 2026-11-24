# arch-593-host-rows

Goal: run the D49 client-path harness's macOS and Windows Electron rows (#593).

Status: macOS rows pass (chromium, electron; open-codecs skips off Linux by design) after the
harness moved the server data to a short temp folder (socket over sun_path under a deep
FIN_PREVIEW_TARGET).

Next step: review, land; record the rows on #593.

Blockers/questions:
- Windows rows: the SSH key for the Windows PC is not on the Mac host; pending.

Last verification: vitest harness-run-env (5 passed); harness client-path on macOS (2 passed, 1 skipped).
