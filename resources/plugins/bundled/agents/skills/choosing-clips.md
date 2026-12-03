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
fin media thumbs a3 --at 1:10,1:12,1:19
fin clip insert --track t1 --at end --asset a3 --in 1:10.4 --dur 9.2s --mode overwrite
fin marker add --at 42s --label "pick 1: laughs at the score, clean start" --dur 9.2s
fin listen --from 42s --to 51.2s
fin look --at 42.5s,50.8s --size 640x360
```

Listening and looking measure the timeline, not the source, so inspect a source with thumbnails
first (`fin media thumbs a3 --at 1:10` takes source times), then place the candidate on your
branch so the person can play it. Take the time it landed at from the insert's `resolved` echo
(`at`; 42 s here is only an example) and put the marker and the final listen there: what looked
clean in thumbnails may still be cut mid-breath.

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
