---
slug: trim-and-ripple
title: Trim and ripple
summary: Moving edit points with trim, roll, slip and slide, and knowing what each one shifts.
version: 1
---

## When to use it

When a cut comes in too early or too late, a pause needs tightening, or a clip should show a
different part of its source without changing the edit's length. Choose the edit by what must
stay fixed.

## The four ways to move a cut

| You want | Command | What moves |
| --- | --- | --- |
| A clip shorter or longer, later material follows | `fin clip trim c4 --end -0.5s` (ripple) | everything after the edge |
| The cut point moved, total length unchanged | `fin clip trim c4 --end +0.5s --mode roll` | the shared cut: the neighbour's edge moves with it, so its length changes the opposite way |
| Different source frames, same position and length | `fin item slip c4 +1s` | the source under the clip only |
| The clip moved between its neighbours | `fin item slide c4 -0.5s` | the neighbours' adjoining edges |

- Deltas are signed: `--start +1s` cuts one second off the head, `--end -1s` cuts one second off
  the tail.
- `--mode overwrite` changes the clip and leaves a gap or covers its neighbour instead of moving
  later material.
- `fin item trim img1 --end -1s` does the same for any item (images, graphics, captions). Clips ripple by
  default; other items overwrite.
- To remove a stretch in the middle, split at both ends and delete the piece with ripple:
  `fin item split c4 --at 12s`, again at the far end, then `fin clip delete c9 --mode ripple`
  for the new middle piece (the split binds the new id; read it from the result).

## Worked example

The speaker pauses for too long before their next sentence at the end of clip `c6`.

```
fin view --range 30s..40s --detail --budget 800
fin listen --from 33s --to 37s
fin clip trim c6 --end -0.8s --dry-run
fin clip trim c6 --end -0.8s
fin view --range 30s..40s --budget 600
```

`fin listen` tells you where the silence is, so you trim to the breath rather than into the next
word. The result echoes `edgePosition`, the new edge time: compare it with the silence you measured.

## What to check after

- The words either side of the cut are whole. Listen across the cut, not just to the clip.
- Linked audio and picture moved together, and items on other tracks still line up with what they
  belong to (captions, graphics, music hits).
- A roll kept the total length; a ripple changed it by exactly the delta.
- Transitions at the cut still have enough source on both sides; a trim can make one impossible.

## Usual mistakes

- Rippling when the cut should roll, which pushes the rest of the edit out of sync with music
  or captions on other tracks.
- Trimming beyond the source: the clip cannot get longer than the media under it. Slip first,
  or accept a shorter cut.
- Cutting on a time read from an earlier view. After any ripple, every later time has moved;
  view again before the next edit.
- Trimming in many tiny steps. Measure once, make one edit, check it.
- Using a negative delta on `--start` when you meant to shorten the head: `+` shortens the head,
  `-` extends it.
