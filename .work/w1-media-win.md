# w1-media-win

Goal: Windows 11 rows for #489, #492, #493, #494 (media); #462 checked.

Status: #489, #492, #494 fixed; Windows targeted runs pass.

Next step: #493 after the owner's choice (MF no-frame code; excluded HW encoder); Linux checks; Codex review; land.

Blockers/questions:
- #493 waits on the owner (error-code change, test strictness switch).
- #462 left: media.svgCheck.ts and svg-check.ts are changed by the open svg-fonts branch.

Last verification: Windows: fin-shm commit, commit_confined_windows, commit_no_replace; fin-workers media_diag, media_look (--test-threads=4), render_audio; vitest media-render-kind, media-probe-deep, media-look pass.
