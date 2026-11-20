# arch-362-look-cap

## Goal
#362: default `fin look` frame capped at 1,266,000 px (16:9 → 1500x844) as well as 2000 px;
opaque PNGs (looks, thumbs, sprites) written as RGB. Plan: arch-vision.md Task #362.

## Status
- Design decided (Fable review, 2026-11-20); code, tests, specs written.

## Next step
- Run targeted tests (fin look/images, fin-workers png_out/media_look/media_thumbs, finisherd
  agent-builtin-images, e2e lib), then the full set, then Codex review, then land.

## Blockers/questions
- None. No overlap with sp7g-* branches.

## Last verification
- node --test scripts/e2e/layers-lib.test.mjs: pass.
