---
slug: choosing-clips
title: Choosing clips
summary: Ranking candidate moments, setting clean in and out points, and handing back fewer, stronger picks.
version: 1
---

## When to use it

When you are asked for the best moments for a purpose: a social cut, a highlight, a quote, a
reaction. The goal is a short list the person can judge quickly, not every match you found.

## What makes a good clip

- **It answers the request.** Rank first by fit: the topic, the feeling, the kind of shot.
- **It stands alone.** It starts and ends cleanly and makes sense without the minutes around it.
  A clip that needs the previous question to be understood is weak unless the question comes too.
- **It starts late and ends early.** Begin as close to the point as the sense allows; end once it
  has landed, not on the trailing "so, yeah".
- **The picture holds up.** Focus, framing, no one walking through, no obvious jump.
- **The sound holds up.** No word clipped at either edge, no loud noise under the key line.

## Worked example

Asked for two moments where the guest reacts to the result, under 15 seconds each.

```
fin listen --from 0s --to 4:00
fin look --at 1:12,2:48 --size 640x360
fin clip insert --track t1 --at end --asset a3 --in 1:10.4 --dur 9.2s --mode overwrite
fin marker add --at 0s --label "pick 1: laughs at the score, clean start" --dur 9.2s
fin view --budget 600
fin listen --from 0s --to 9.2s
```

Place each candidate on your branch so the person can play it, and mark it with a short reason.
Read the place where it landed from the insert's result before you add the marker, and listen to
the placed range: what sounded clean in the source may be cut mid-breath.

## What to report

For each candidate: the source asset, the in and out points, where it sits on your branch, one
sentence on why it fits, and what is weak about it if anything (a soft focus, a cough at the
end). Then say what you looked at and did not pick, briefly, so the person knows the search was
wide.

## What to check after

- Every candidate is placed where its marker says, with the in and out you reported.
- Each one plays cleanly from the first frame to the last, picture and sound.
- No two candidates are the same moment from different angles, unless that was asked for.
- The count is what was asked for or fewer. Never pad to reach a number; say why there are fewer.

## Usual mistakes

- Choosing by label or caption text without looking at the shot.
- Cutting in on the first word. Leave a few frames of breath before it.
- Ending on the speaker's eyes leaving the camera or a reach for water.
- Ranking long clips first because they contain more; shorter usually lands harder.
- Overwriting or rippling other material on the branch while placing candidates.
