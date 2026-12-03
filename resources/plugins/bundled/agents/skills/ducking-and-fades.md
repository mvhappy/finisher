---
slug: ducking-and-fades
title: Ducking and fades
summary: Lowering music under speech with gain keyframes, and smoothing starts, ends and cuts with fades.
version: 1
---

## When to use it

When music or effects compete with speech, when a clip starts or ends with a click or a sudden
jump, or when two pieces of sound need to blend across a cut.

## Fades

Fades, gains and keyframes below go on the audio clip's own id: the `A…` line in `fin view` that
shares the picture clip's `⟷ lk…` group.

- `fin param set c9 audio.fadeIn 1.5s` and `fin param set c9 audio.fadeOut 2s`: a clip's fade
  in and out. Even a few frames of fade removes a click at a hard audio cut.
- `fin transition set --between c4 c5 --dur 0.5s --kind crossfade --curve equalPower`: blends
  two neighbouring audio clips. Equal power keeps the level steady through the middle; linear
  can dip.

## Ducking

Ducking lowers music only while someone speaks, then brings it back. Here it is done with
keyframes on the music clip's `audio.gain`.

- `fin keyframe set c20 audio.gain --at 4.6s 0dB --interp linear`: a keyframe on the gain.
  **Keyframe times are relative to the item's start**, not to the timeline: subtract the clip's
  start time from the timeline time.
- `fin keyframe remove c20 audio.gain --at 4.6s`: removes one.

**Not available yet:** automatic ducking driven by the dialogue track. Place the keyframes from
the speech you measure with `fin listen`.

## Worked example

Music clip `c20` starts at 10 s on the timeline. Speech runs from 15 s to 22 s.

```
fin listen --from 14s --to 23s
fin keyframe set c20 audio.gain --at 4.6s 0dB --interp linear
fin keyframe set c20 audio.gain --at 5s -12dB
fin keyframe set c20 audio.gain --at 12s -12dB --interp linear
fin keyframe set c20 audio.gain --at 12.8s 0dB
fin listen --from 14s --to 23s
```

The music starts dipping just before the first word (15 s on the timeline is 5 s into the clip)
and comes back up after the last one. Ten to fifteen decibels under speech is a usual range;
less if the music matters, more for dense speech.

## What to check after

- Speech is clear over the whole ducked span, at its first and last words too.
- The music returns smoothly, not with a jump in the gap between two sentences.
- Short gaps in speech do not cause the music to bounce up and down; hold it down across them.
- Fades end on the clip's edges: a fade-out longer than the clip is a mistake.

## Usual mistakes

- Placing keyframes at timeline times. Their times are item-relative.
- Ramps so fast they sound like a switch, or so slow they cover the first word.
- Ducking with a whole-track gain change, which also lowers the music where nobody speaks.
- Fading dialogue in at the start of a sentence, which swallows the first syllable.
