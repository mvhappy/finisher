---
slug: fixing-from-review
title: Fixing from review
summary: Working through a list of review problems one at a time, with the smallest edit each and nothing else moved.
version: 1
---

## When to use it

When you are handed a list of problems, usually from a critic or a person's review, and asked to
make them go away without disturbing the rest of the edit. You work on your own branch; someone
else decides about merging it.

## The loop, for each problem

1. **Locate it.** View the named range with detail; listen or look if the note is about sound or
   picture. If the note's time has moved since it was written (an earlier fix rippled), find the
   item by its id instead.
2. **Confirm it.** If you cannot see the problem, do not invent a fix; report it as not found.
3. **Make the smallest edit.** Prefer the edit that keeps everything else in place: a roll
   rather than a ripple, an overwrite rather than an insert, a parameter rather than a new
   effect. Dry-run it when the effect on other items is not obvious.
4. **Check the same spot again,** and the items either side.
5. **Move on.** Note the command that fixed it.

Take problems in the order given, unless one depends on another (a level fix after the trim
that changes what plays there).

## Worked example

Note: "tl1 / V1, c8 at 00:41.2: the cut cuts off the end of 'really'; extend c8 by about 0.3 s."

```
fin view --range 39s..44s --detail --budget 600
fin listen --from 40s --to 43s
fin clip trim c8 --end +0.3s --mode roll --dry-run
fin clip trim c8 --end +0.3s --mode roll
fin view --range 39s..44s --detail --budget 600
fin listen --from 40s --to 43s
```

A roll moves the cut without shifting anything later, so captions and music on other tracks keep
their sync. A ripple here would have pushed the rest of the timeline 0.3 s later: something the
note did not ask for.

## When to stop and say so

- The fix would change something outside the problem: shift later clips, drop or add a track,
  alter timing the note did not mention.
- The command you would need does not exist.
- The note is unclear or contradicts another note.

Leave that problem, say why, and carry on with the rest. If a fix goes wrong, `fin undo` takes
it back; do not patch over it.

## What to report

One line per problem, in the order given:

- `fixed`: the command that did it, e.g. `fin clip trim c8 --end +0.3s --mode roll`.
- `not fixed`: the reason (not found, would move other material, needs a decision).

## Usual mistakes

- Fixing several problems with one broad edit that is hard to review or undo.
- Rippling by default and breaking sync elsewhere.
- Reusing the note's times after an earlier fix moved them.
- Improving things nobody asked about while you are there.
- Reporting a problem as fixed without checking the spot again.
