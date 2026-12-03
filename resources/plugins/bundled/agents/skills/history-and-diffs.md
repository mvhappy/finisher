---
slug: history-and-diffs
title: History and diffs
summary: Reading a branch's records to see what changed, who changed it and how it differs from its target.
version: 1
---

## When to use it

When you need to know what an edit actually did, not what its summary says: before a review,
when a result looks wrong, or when deciding whether to merge a child's branch.

## The commands

- `fin log --limit 20`: the branch's records (`kind: "page"`), newest first: each one's
  author, kind and how many ops and changes it holds (`opsTotal`, `changesTotal`). Page back
  with `--before`.
- `fin log 01JDZ3K1W9TB`: one record (`kind: "record"`): its `ops` and `changes`, the first
  20 of each; past 20, `opsTotal` and `changesTotal` give the full counts.
- `fin log --branch agent.editor-1 --limit 20`: another branch's records.
- `fin branch ls --all`: every branch, including archived ones, and where each was forked from.
- `fin review show r1`: a review item's change list (the transactions that would merge),
  decisions and comments; `stale` means a head moved since it was planned.
- `fin view --branch agent.editor-1 --range 0s..30s --budget 800`: the result itself.

Review and transaction ids are ULIDs; `r1` and the ids below are examples.

**Not available yet:** a direct diff between two branches' timelines. Compare them with the same
`fin view` range on each branch, and with the records `fin log` lists since the fork.

## Worked example

Find what a child's branch changed before you judge it.

```
fin branch ls
fin log --branch agent.editor-1.fixer-1 --limit 15
fin log 01JDZ3K1W9TB
fin view --branch agent.editor-1.fixer-1 --range 30s..50s --detail --budget 800
fin view --branch agent.editor-1 --range 30s..50s --detail --budget 800
```

Agent branches are named `agent.<role>-<n>`, and a child's is its parent's name plus
`.<role>-<n>`; the names and transaction ids above are examples. Read the records first
(`fin log 01JDZ3K1W9TB` shows what one touched), then view the same range on the child's
branch and on your own, the one it will merge into. Look for changes that no record explains,
and for records that touched more than the task asked for.

## Reading records well

- Authors are named on each record: the person, the plain default author, or an agent role and
  session. Undo works
  per author, so authorship also tells you who can take a change back.
- A record's operations say exactly what moved: a ripple trim lists every item it shifted.
- An undo is itself a record. A change that was made and undone leaves two records and no
  difference in the result.
- Merges show as records of their own; `fin revert 01JDZ3M8K2QF` undoes one, given its id.

## What to check after

- Every change you saw in the views is accounted for by a record.
- No record touches tracks, items or timelines outside the task.
- You compared the same range, with the same budget, on both branches.

## Usual mistakes

- Reading only the newest record when the change came in several.
- Comparing different time ranges because a ripple moved everything later; use the item ids.
- Taking a summary's word for what changed.
- Forgetting archived branches, which `fin branch ls` hides without `--all`.
