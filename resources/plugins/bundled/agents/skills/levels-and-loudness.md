---
slug: levels-and-loudness
title: Levels and loudness
summary: Measuring loudness and peaks, setting dialogue as the reference, and balancing tracks to a delivery target.
version: 1
---

## When to use it

Whenever sound is part of the task: before a render, when dialogue jumps in level between clips,
or when the person names a platform or a loudness target.

## Measure first

`fin listen` measures a range of the timeline on the server: integrated loudness, loudness range,
true and sample peaks, clipping, silences and the loudest moments, for the mix and for each
track. It reports; it never changes anything, and the mix is never normalised for you.

- `fin listen --from 0s --to 30s`: a summary, one line for the mix, one per track, then notes.
- `fin listen --json`: the full result for the whole timeline.
- `fin listen --no-wait` returns a job at once; `fin wait j42`, with that job's id, waits for
  it (job ids are ULIDs; `j42` is an example).

## Targets

Use the target the delivery asks for. When none is given, a common choice for online video is
about −14 LUFS integrated with true peak at or below −1 dBTP; spoken-word pieces are often a
little quieter. Keep the loudness range modest for small speakers: speech that swings widely is
tiring on a phone.

## The controls

Clip gains and audio effects go on the audio clip's own id: the `A…` line in `fin view` that
shares the picture clip's `⟷ lk…` group.

- `fin param set c4 audio.gain -3dB`: one clip's gain (−96 to +24 dB). Fix a hot or quiet clip
  at the source.
- `fin track set t3 gain -2dB`: a whole track, for the balance between dialogue, music and
  effects.
- `fin effect add c4 compressor --set threshold=-20dB --set ratio=3`: evens out a speaker who
  swings between loud and soft; `makeup` adds gain back after it.

**Not available yet:** a gain on the mix as a whole, and effects on a track rather than a clip.
Reach the target through clip and track gains.

## Worked example

```
fin listen --json
fin track set t3 gain -4dB
fin param set c11 audio.gain 3dB
fin listen --from 0s --to 2:00
```

Read the dialogue track's loudness first: it sets the standard. Bring quiet and loud speech
clips to it, then set the music and effects tracks beneath it, then measure the mix again.
Each change you make should move a number you read; if it did not, undo it.

## What to check after

- Integrated loudness of the mix is within about 1 LU of the target.
- True peak is at or below the ceiling and nothing clips; `fin listen` names clipping moments.
- Dialogue is even between clips and speakers, not just on average.
- The loudest moments it lists are ones you expect (a music hit, a laugh), not a stray noise.

## Usual mistakes

- Turning everything down to fix one loud clip.
- Reading only the mix: a quiet voice can hide under music while the total looks fine.
- Chasing a target with compression until speech sounds squashed.
- Measuring once before the edit is final; any trim or new clip changes the numbers.
- Treating clipping already in the recording as fixable by gain. Report it instead.
