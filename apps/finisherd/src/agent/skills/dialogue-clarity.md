---
slug: dialogue-clarity
title: Dialogue clarity
summary: Making speech clear with level, EQ, de-essing, gating and gentle compression, in that order.
version: 1
---

## When to use it

When speech is hard to follow: muddy, boomy, harsh on "s" sounds, buried under room noise, or
uneven between words. Clarity comes first from level and balance; processing helps only after.

## The order of work

1. **Level and balance** (see the levels topic: `fin guide levels-and-loudness`). Many clarity
   problems are music or effects too loud under speech.
2. **High-pass.** Remove rumble below the voice: around 80 to 100 Hz for most voices.
3. **Mud and boom.** A gentle cut somewhere between 200 and 400 Hz if the voice sounds boxy.
4. **Presence.** A small boost around 2 to 5 kHz helps words cut through; a little goes far.
5. **Sibilance.** A de-esser on harsh "s" sounds, usually between 5 and 8 kHz.
6. **Noise between words.** A gate can lower room noise in pauses; set its range so the noise
   drops, rather than vanishes, or the pauses sound unnatural.
7. **Evenness.** Gentle compression (a ratio of 2 to 4) smooths words that jump in level.

## The commands

Audio effects (`eq`, `deEsser`, `gate`, `compressor`) go on clips of an audio track; on a
picture clip they are refused (`TRACK_KIND_MISMATCH`). Use the audio clip's own id: the `A…`
line in `fin view` that shares the picture clip's `⟷ lk…` group (`c4` below). EQ bands are flat
settings (`band1Type`, `band1Freq`, `band1Gain`, `band1Q`, up to band 8), all off to begin with.

- `fin effect add c4 eq --set band1Type=highPass --set band1Freq=90Hz`
- `fin effect add c4 deEsser --set frequency=6500Hz --set threshold=-30dB`
- `fin effect add c4 gate --set threshold=-50dB --set range=-12dB`
- `fin effect add c4 compressor --set threshold=-20dB --set ratio=3`
- `fin effect ls c4` and `fin param set c4 effects.fx6.band2Gain -3dB`: read and adjust.
- `fin schema param --scope effect`: every setting with its range.

**Not available yet:** noise reduction beyond gating, and effects on a whole track.

## Worked example

A presenter on `c4` sounds boomy and a little harsh.

```
fin listen --from 0s --to 20s
fin effect add c4 eq --set band1Type=highPass --set band1Freq=90Hz --set band3Type=peak --set band3Freq=300Hz --set band3Gain=-3dB
fin effect add c4 deEsser --set frequency=6500Hz
fin effect ls c4
fin listen --from 0s --to 20s
```

Apply the same chain to every clip of the same speaker and microphone, so they sound alike.

## What to check after

- Speech is clearer without sounding thin: a high-pass set too high removes the voice's body.
- "S" sounds are softer, not lisped.
- Pauses still sound like the room, not like a hole.
- Loudness changed by the processing has been measured again with `fin listen`.

## Usual mistakes

- Processing before fixing the balance with music.
- Large EQ boosts. Cut what is wrong before boosting what is missing.
- A gate that chops the starts and ends of quiet words.
- Different chains on clips of the same voice, so it changes character at each cut.
- Promising to remove noise or clipping that is in the recording; report what cannot be fixed.
