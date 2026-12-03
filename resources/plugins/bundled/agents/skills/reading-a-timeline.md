---
slug: reading-a-timeline
title: Reading a timeline
summary: Reading fin view's screenplay lines closely enough to find gaps, overlaps, sync slips and stray items.
version: 4
---

## When to use it

Before judging or changing an edit, and whenever a summary says something was done and you need
to see that it was. The screenplay is the shortest faithful picture of a timeline.

## How the lines read

```
== tl1 "Main" 1080x1920 30fps 00:42.0  V1=t1 V2=t2 A1=t3 C1=t4
00:00.0–00:04.0  V1  c1 clip a1 [0.0s+4.0s]  ⟷ lk2
00:00.0–00:04.0  A1  c4 clip a1 [0.0s+4.0s]  ⟷ lk2
00:04.0–00:07.5  V1  c2 clip a1 [2.0s+3.5s] fx: colorAdjust=fx1
00:06.0  ──  marker m1 "drop"
```

- The header gives the timeline id, name, size, rate, length and each track as `name=id`.
  `V1`, `A1`, `C1` are default track names, not positions; a renamed track shows its new name.
  Muted, solo or locked tracks and track gains are flagged there (`A1=t3(mute)`).
- Each line is a time range, a track name, an item id, its kind and source. `[2.0s+3.5s]` is
  the source in point and length.
- After that come the settings that differ from the defaults: speed (`x1.5`), opacity, gain,
  fades, effects (`fx:`), keyframed settings (`kf:`), and `⟷ lk…` for link groups.
- Transitions and markers have their own lines.
- When the budget is short, details, caption text and runs of items fold first
  (`c1…c3 3 clips`), then the tail is cut; `elided` says what was left out and how to page on.

## The commands

- `fin view --range 20s..35s --detail --budget 1200`: one stretch in full.
- `fin view --track t3 --budget 800`: one track.
- `fin view --timeline tl1 --offset 120 --budget 1500`: the next page after a cut tail.
  `--offset` counts one timeline's lines, so name the timeline (or a track) when there are several.
- `fin view --branch review-intro --budget 1500`: another branch's timeline.
- `fin track ls`, `fin effect ls c2` and `fin status`: tracks, effects and project state.

## Worked example

Check that the audio under the new interview cut stayed in sync.

```
fin view --range 0s..60s --track t1 --budget 800
fin view --range 0s..60s --track t3 --budget 800
fin view --range 18s..26s --detail --budget 600
```

Each picture clip and its audio should share a link group and the same time range and source
in point. A difference in either is a sync slip.

## What to look for

- **Gaps:** on one track, an item ending before the next one starts.
- **Overlaps and flash frames:** an item a frame or two long, usually left by a trim.
- **Sync:** linked items with different ranges or source in points.
- **Strays:** items on tracks the request never mentioned, or after the timeline's intended end.
- **Settings:** a forgotten mute in the header, a gain or opacity nobody asked for, an effect
  switched off (`(off)`).
- **Others' changes:** when another author changed the branch since your last read, the answer
  carries `since`: each record's rev, author and the ids it changed (`fin log <txId>` shows
  the rest). Read before you write, and look at those before you edit the same things. When
  `othersTotal` is longer than the list, or `throughRev` is below `rev`, read again.
- **A refused write:** every write is judged from your last read. When another author changed
  what it touches since, it is refused `CONFLICT` (`CHANGED_SINCE_SEEN`, `MOVED_SINCE_SEEN`):
  the fix names the author, `details.lines` the rev and each change. Read the branch
  (`fin view`), decide, then send the edit again; nothing retries it for you. A
  `HISTORY_REWOUND` naming `seenRev` means your last read came before the branch was rebuilt or
  rewound: only a read like `fin view` or `fin status` moves it (`fin log` does not).

## Usual mistakes

- Reading the folded summary and assuming the items inside it are fine.
- Taking a large budget for the whole timeline when the question is about one range.
- Confusing a track's name with its id: names can be changed, ids do not change.
- Editing from an old read after `since` named someone else's change to the same items.
- Forgetting other timelines in the project: `fin view` without `--timeline` prints all of them.
