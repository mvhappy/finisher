# e-1114-aac-mix: #1114, macOS exports with an AAC original fail INTERNAL mixDiffers

## Goal
- An export's two mixing passes hear the same samples from an AAC original on macOS (#1114).

## Status
- Fixed in 5e7b41f91: AudioToolbox's AAC decode depended on the caller's stack phase; each decoder now runs on its own thread. Regression test tests/audio_toolbox_stack.rs.
- 8017845d6 (the 'use-after-free' fix) reverted here: its evidence was this stack-phase effect.
- Verified on the M4: iPhone fixture with audio (all four row 4 templates), afconvert .m4a and .caf (av1-web, master-16x9-1080p) through finisherd; fin-codecs tests and clippy; fin-workers audio/render tests.

## Next step
- Lane e: review, merge into e-823-macos; close #1114 once landed.

## Blockers/questions
- None.

## Last verification
- 2026-12-04 CET: see the #1114 comment for commands and results.
