# md1-227-curve-edges (#227, RENDER-9)

## Goal
A range whose edge is not a whole sample mixes exactly like the full mix's slice under a fade,
crossfade side or keyframed gain/pan (today off by up to 4.4e-6 FS).

## Status
Stopped before implementation: any fix moves cross-platform goldens (owner decision needed).
- A0 `09-ntsc` (range from 1001/30000 = sample 1601.6, inside c1's fade-in): its output must
  change, so its hash moves and `AUDIO_VERSION` (fin-audio and fin-media) goes 5 → 6.
- Eval corpus: ranges cut gain segments by design (`audio_ranges_cut_segments`), so every plan
  that carries uncut bounds changes those rows of `expected.json` and `NON_CAPTION_DIGEST`.

## Design (proposed, not built)
- fin-core `audio_item`: segments are the full evaluation's pieces (breakpoints over the item's
  extent clipped to the enclosing nested extents: `floor` plus a new ceiling), keeping only
  those meeting `[from, to)`; the first may start before `from`, the last end after `to`.
- Pan too: a cut pan piece also puts a control point at the cut sample.
- Mixer unchanged: pieces, progress and control points then equal the full mix's (bit exact).
- Tests: tighten `fractional_edges_on_fades_are_bounded` to bit exact; add keyframed gain,
  keyframed pan, crossfade side and nested cases at fractional, off-grid edges.

## Next step
Owner: accept the A0 09-ntsc / AUDIO_VERSION bump and corpus re-pin, or choose another route.

## Blockers/questions
- Effect number segments are cut at `preRoll.from` and `to` the same way (keyframed effect
  params near a fractional range end); in scope or a follow-up issue?

## Last verification
Analysis only (no build): code paths read, A0 plans and corpus rows inspected.
