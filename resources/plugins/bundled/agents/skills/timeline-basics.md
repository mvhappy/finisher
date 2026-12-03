---
slug: timeline-basics
title: Timeline basics
summary: Reading where things are, placing clips, and making one small edit at a time on your branch.
version: 1
---

## When to use it

At the start of any editing task, and whenever you are unsure what is on the timeline. Every
edit in Finisher is a command against a branch; your session's branch is yours to try things on,
and the person decides what is merged.

## How the timeline is named

- Timelines are `tl1`, `tl2`…; tracks `t1`, `t2`…. `V1`, `A1`, `C1` are track names: the
  defaults a track gets at creation, which `fin track set t3 name Music` can change. Each
  timeline's header line maps names to ids (`A1=t3`).
- Items carry their kind in the id: clips `c4`, images `img1`, graphics `g1`, captions `cap2`,
  nested timelines `nst1`, adjustment layers `adj1`. Assets are `a3`, markers `m1`, link groups
  `lk2`, transitions `tr1`, effects `fx1`.
- Times take `12.4s`, `00:12.4`, `01:00:12.4`, `62/5` or frames at the timeline rate (`f300`).
  Placement points also take `after:c4` and `end`.
- Commands that name no track or item act on the first timeline unless `--timeline` says
  otherwise.

## The commands

- `fin status`: branch, head, timelines, tracks and warnings in one page. Start here.
- `fin view`: the timeline as screenplay lines in time order. Keep it small with `--budget`,
  `--range` and `--track`; ask for `--detail` only around the spot you are about to change.
- `fin asset ls` and `fin track ls`: ids, kinds, durations.
- Clip insert (below), `fin item move c4 --to 20s`, `fin item split c4 --at 12s` and
  `fin clip delete c4`: the basic cuts.
- `fin look --at 12s,14s`: frames, when the picture matters more than the line.

## Worked example

Put the first four seconds of asset `a2` after clip `c3` on the main video track, then check it.

```
fin status
fin view --range 8s..20s --budget 600
fin clip insert --track t1 --at after:c3 --asset a2 --in 0s --dur 4s --dry-run
fin clip insert --track t1 --at after:c3 --asset a2 --in 0s --dur 4s
fin view --range 8s..24s --budget 600
```

The dry run shows what would be inserted and what would shift without committing anything. The
insert ripples by default, so everything after `c3` moves later by four seconds; add
`--mode overwrite` when the material after it must stay where it is. A clip with audio brings
its linked audio onto an audio track; `--no-audio` leaves it behind.

## What to check after

- The new item sits where you meant, with the in point and length you asked for.
- Later items moved only if you meant them to (ripple) and stayed put if you did not (overwrite).
- Linked audio landed on the track you expect, still in sync (`⟷ lk…` on both lines).
- No gap or overlap appeared at the cut: look at the lines either side of it.

## Usual mistakes

- Editing from memory. Look at the range first, edit, then look again: a command that succeeded
  is not proof the result is what you meant.
- Pulling a whole timeline into context with a large budget when one range would do.
- Forgetting that ripple moves everything after the edit, on every track the link group touches.
- Mixing up a track's name (`V1`) with its id (`t1`); commands take the id.
- Touching tracks or clips the request did not mention.
- Committing a guess. When unsure, run the command with `--dry-run` first.
