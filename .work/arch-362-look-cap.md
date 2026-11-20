# arch-362-look-cap

## Goal
#362: default `fin look` frame capped at 1,266,000 px (16:9 → 1500x844) as well as 2000 px;
opaque PNGs (looks, thumbs, sprites) written as RGB. Plan: arch-vision.md Task #362.

## Status
- Design decided (Fable); code, tests, specs done; Codex reviews 1+2 fixed (e2e pins, help, sweep, thumbs/strip recipe v2).

## Next step
- Full set running (debuginfo off, disk watchdog); then re-review, land.


## Blockers/questions
- None. No overlap with sp7g-* branches.

## Last verification
- Targeted: fin look/images 6, png_out 4, media_look/thumbs/images/captions/blend, cli_look_fit_online, finisherd images 45, e2e lib: pass.
