# fu-723c-own-frame

## Goal
#723 cause C (placement 57, 198): below a record of ours' author, or an earlier op of ours,
the judge reads an overwrite's span end and a trim's or slide's neighbours in her frame.
Stacked on `fu-723a-cut` (A), itself on `fu-723b-readback` (B).

## Status
- Span ends read back with `Assoc::Before` (`seen_pos::back_as`, `seen_frame::span_end`).
- Neighbour skip list in `seen_frame` (removed or moved off its place, not put back later).
- sp4 §4.3 own-frame note added. Seeds 1-200 at 4096: 0 failures on the full stack.
- Floors (#721): every share within 0.2‰ of the constants; excused ≤0.37%, gated ≤25.5%:
  no constant moves.

## Next step
Review; merge after `fu-723a-cut`. Then close #723 citing the merges.

## Blockers/questions
- Design judge: an own *slide* is a `path: start` move, so the neighbour read skips the slid
  item. Bob trims `c2`'s end -3; alice slides `c2` +1; ours trims `c3`'s start -2 (or slides
  it): refused before C, passed now. The oracle cannot check it (her slide does not commute
  with his trim: `Skipped`). Refine "moved" to "no longer between its neighbours"?

## Last verification
- 2026-11-25: `cargo test -p fin-core`, `cargo test -p fin-store --test seen_rev`, clippy
  `-D warnings` on fin-core, `node scripts/gates.mjs` (56 of 56) pass.
