# l3-600-svg-verdict

## Goal
Issue #600: svg-verdict residuals after #277 (O_NOCTTY on the font copy, racy-stamp
hash cache on a monotonic clock too, test gaps).

## Status
- Done: FONT_COPY_FLAGS (O_NONBLOCK | O_NOCTTY) for media.svgCheck's font copy.
- Done: svg-verdict keeps a hash only once its identity is seen unchanged > 2 s on the
  monotonic clock; a future stamp settles on that alone; observations bounded (1024).
- Done: tests for the 2 s boundary, clock step, future stamp, the bound, the lstat-to-open
  swap, the font flags; the ensure FIFO fake refuses non-regular files (fails fast).
- Left to #583's lane: O_NOCTTY in svg-faces.ts (font open) and fin-node svg_stage.rs
  (stagedBlake3); the lstat-to-open window of hashInPlace needs svg_stage.rs.
- Issue item 4 (ensure without a BLAKE3 follows links): a decision, no change.

## Next step
Review and merge into sp4c-edit-breadth; close #600 only once #583 covers its O_NOCTTY items.

## Blockers/questions
- None.

## Last verification
- vitest (repo root) svg-verdict, media-svg-check, media-svg-faces, media-look-kind: 113 passed.
- finisherd tsc --noEmit: clean; check-file-size: ok; gates.mjs: all 54 passed.
