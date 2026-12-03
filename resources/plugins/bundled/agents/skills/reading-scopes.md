---
slug: reading-scopes
title: Reading scopes
summary: What waveform, parade and vectorscope readings mean, and how to judge exposure and colour from frames today.
version: 1
---

## When to use it

When you must judge brightness and colour more reliably than "looks fine": matching shots,
checking a look, or deciding whether a shot can be saved at all.

**Not available yet:** scope readings (waveform, RGB parade, vectorscope, histogram) as a
command. Today you judge from frames (`fin look --at 12s`), with the habits below, and you say in your
report that the judgement was visual. If the person shares a scope image, read it as described
here.

## What each scope tells you

- **Waveform (luma).** Brightness from black (bottom) to white (top) across the frame, left to
  right. Detail sitting flat at the top is clipped; flat at the bottom is crushed. Faces usually
  sit a little above the middle.
- **RGB parade.** The same, split into red, green and blue. Where something should be neutral
  (a white wall, a grey shirt) the three should line up; a raised channel is a cast.
- **Vectorscope.** Hue as an angle and saturation as distance from the centre. Neutrals cluster
  at the centre; skin tones of every complexion fall along one line between red and yellow. A
  cloud pulled away from the centre on neutrals is a cast.
- **Histogram.** How many pixels at each brightness. Piled against either edge means lost detail.

## Judging from frames today

```
fin look --at 11s,13s --size 960x540
fin look --at 11s,13s --out looks/compare
fin effect ls c5
fin media probe a4
```

- Look at the same kind of area in both frames: a face against a face, a wall against a wall.
- Highlights: a sky or window with no texture is clipped; correcting exposure down will not
  bring it back, so do not try hard.
- Shadows: a dark area with no detail is crushed; lifting it brings noise, not detail.
- Casts: find something that should be neutral and ask which colour it leans toward.
- Skin: should look natural and consistent across a cut; casts show there first.
- `fin media probe a4` tells you whether a source is HDR or an unusual class, which explains a
  shot that looks wrong in every frame.

## What to check after

- Each judgement in your report names the frames it came from (time and clip).
- Anything that needs a real scope to settle is flagged as uncertain, not presented as measured.
- After a correction, the same frames were looked at again.

## Usual mistakes

- Treating a visual judgement as a measurement.
- Comparing frames taken at different moments of a shot whose light changes.
- Pushing exposure to fix a clipped sky; it darkens everything else and the sky stays flat.
- Judging skin by one person under mixed light; check a second frame or a second person.
