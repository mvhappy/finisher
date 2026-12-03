---
slug: undo-and-history
title: Undo and history
summary: Taking back an edit cleanly with undo, checkpoints and try branches instead of patching over it.
version: 1
---

## When to use it

When an edit did not do what you meant, when you want a safe point before a risky series of
changes, or when you want to try an idea you may throw away. Undo is cheaper and clearer than a
second edit that compensates for the first.

## The commands

- `fin undo`: takes back your own last edit. Undo stacks are per author, so you never undo the
  person's work or another session's by accident. `fin redo` puts it back.
- `fin checkpoint before-tighten`: names the current head. `fin undo --to before-tighten` takes
  back everything you did since, as one step.
- `fin log --limit 10`: the branch's records, newest first, with how many ops each holds
  (`opsTotal`). `fin log 01JDZ3K1W9TB` shows one record's `ops` and `changes`.
- `fin try tighten-intro`: forks a try branch and switches to it. `fin try keep` merges it back;
  `fin try drop` archives it and returns you to where you were.
- `fin revert 01JDZ3M8K2QF` undoes a merge on the branch, given the merge's id from `fin log`.

Transaction and merge ids are ULIDs read from `fin log`; the ones here are examples.

## Worked example

You are about to tighten every pause in the first minute and are not sure it will play well.

```
fin checkpoint before-tighten
fin clip trim c2 --end -0.4s
fin clip trim c5 --end -0.6s
fin view --range 0s..60s --budget 800
fin undo --to before-tighten
fin log --limit 5
```

If one trim went wrong, `fin undo` alone takes back just that one. If the whole idea was wrong,
`--to` returns to the checkpoint in one step. Either way `fin log` shows the undo as a record, so
the history stays honest.

For a bigger experiment, a try branch keeps it apart:

```
fin try tighten-intro
fin clip trim c2 --end -0.4s
fin view --range 0s..20s --budget 600
fin try drop
```

## What to check after

- `fin view` around the change shows the state you expected to return to.
- `fin log --limit 5` shows the undo, and no edit you meant to keep was taken back with it.
- After `fin try keep` or `fin try drop`, `fin status` shows you on the branch you expect.

## Usual mistakes

- Patching a bad edit with a second edit. Two wrong edits are harder to review than none.
- Undoing several times in a row without looking between them; use a checkpoint and `--to`.
- Expecting undo to reach another author's work. It does not; ask, or use a review to reject it.
- Leaving a try branch open and continuing to edit there by mistake. Check the branch in
  `fin status` before a long series of edits.
- Creating a checkpoint for every single edit. Mark the points you might return to.
