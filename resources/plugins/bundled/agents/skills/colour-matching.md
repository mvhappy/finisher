---
slug: colour-matching
title: Colour matching
summary: Bringing neighbouring shots to one reference with the smallest corrections, one change at a time.
version: 1
---

## When to use it

When shots that should feel continuous do not: a cutaway brighter than the wide, a second camera
warmer than the first, a face that changes colour across a cut. Match first; a look, if one is
wanted, comes after.

## The order of corrections

1. **Pick the reference.** The shot that looks right and appears most, usually the main angle.
2. **Exposure.** Match overall brightness so faces sit at a similar level.
3. **White balance.** Remove casts with temperature (cool to warm) and tint (green to magenta)
   until neutrals look neutral next to the reference.
4. **Contrast and saturation.** Only after the first two, and only as much as needed.

Change one setting at a time and look again: if two change together you cannot tell which one
helped.

## The commands

- `fin effect add c5 colorAdjust`: adds a colour adjustment to a clip; `fin effect ls c5` shows
  its id and settings.
- `fin param set c5 effects.fx3.exposure 0.3`: changes one setting (exposure in EV; contrast,
  temperature and tint from -1 to 1; saturation from 0, where 1 leaves it unchanged).
- `fin schema param --scope effect`: every effect setting with its range and default.
- `fin look --at 12s,15s --size 960x540`: frames to compare. Choose times on either side of a cut.
- `fin media probe a4`: how a source is encoded, including in-band HDR, when one camera looks
  wildly different.

## Worked example

The close-up `c5` (from 12 s) looks brighter and warmer than the wide `c4` before it.

```
fin look --at 11s,13s --size 960x540
fin effect add c5 colorAdjust
fin effect ls c5
fin param set c5 effects.fx3.exposure -0.4
fin look --at 11s,13s --size 960x540
fin param set c5 effects.fx3.temperature -0.15
fin look --at 11s,13s --size 960x540
```

Use the effect id that `fin effect ls` reports (here `fx3`). Each look after a change shows
whether it moved the shot toward the reference or past it.

## What to check after

- Across each cut, faces and neutral surfaces (walls, shirts, sky) read the same.
- Highlights did not clip and shadows did not crush because of an exposure push.
- The reference shot itself is unchanged.
- Shots of the same camera and setup carry the same correction; differences should have a reason.

## Usual mistakes

- Correcting by eye on one frame of a shot whose light changes; check its start and end.
- Using saturation to hide a white-balance cast.
- Matching every shot to the previous one, so errors accumulate along the sequence. Match each
  to the reference.
- Stacking several colour adjustments on one clip where one would do.
- Grading what you were not asked to touch. Leave cuts, timing, audio and captions alone.
- Forcing a match that damages the picture. Flag it instead and say why it cannot match.
