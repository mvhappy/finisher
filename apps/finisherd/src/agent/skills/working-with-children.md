---
slug: working-with-children
title: Working with child sessions
summary: Handing one concrete job to a specialist child session, waiting for it, and merging only what earns it.
version: 1
---

## When to use it

When part of a task has a clear specialty (finding moments, captions, grading, sound, review,
repair) or when a large search can be split into parts that do not overlap. A child works on its
own branch, a child of yours, so nothing it does reaches your branch until you merge it.

## The commands

- `fin agent spawn --role mixer --brief "Even out the dialogue levels on t3"`: starts a child
  and answers `{session, branch}` at once. `--budget` caps it in tokens (`50000`) or money (`2usd`); `--mode` may be
  `plan`, `draft` or `auto`, never more than your own. A long brief can come from a file with
  `@path`.
- `fin agent wait s7`: waits up to 90 s for children to finish and returns `sessions`, each
  with its `session` id, status, branch and summary. A timeout (exit 5) is normal for long
  jobs: wait again.
- `fin agent send s7 "Only the first two minutes"`: steers a running child or prompts an idle one.
- `fin agent ls` lists them (`sessions`, each by its `session` id); `fin agent stop s7` ends one (its branch stays), `fin agent interrupt s7`
  pauses one and `fin agent resume s7` continues it.
- `fin merge agent.editor-1.clip-finder-1`: brings a child's branch into yours when the result earns it.

## Worked example

You need three short candidate moments about the product launch while you keep editing the intro.

```
fin agent spawn --role clip-finder --brief "Find up to 3 moments where the speaker explains why the launch slipped; each must stand alone in under 20s." --budget 40000
fin view --range 0s..30s --budget 600
fin agent wait s7
fin agent ls
```

When the summary comes back, look at the child's branch before merging:

```
fin view --branch agent.editor-1.clip-finder-1 --budget 800
fin merge agent.editor-1.clip-finder-1
fin view --range 0s..60s --budget 800
```

Use the session id and branch name that the spawn returned: session ids are ULIDs, and a child's
branch is its parent's name plus `.<role>-<n>`. The ones above are only examples.

## Writing a good brief

- One job, stated as a result you can check: "three candidates under 20 s each", not "help with
  clips".
- The limits: which timeline, which tracks or media, what must not change.
- What to hand back: the summary format you want and what to say about weak spots.
- For several children over a large job, give each a disjoint part so they do not find the same
  moment twice.

## What to check after

- The child's summary matches its branch: view the branch rather than trusting the summary.
- The merge touched only what the job was about. A conflict means your branch and the child's
  both changed the same thing; read it before choosing.
- Children you no longer need are stopped.

## Usual mistakes

- Spawning a child for a two-command edit you could make yourself.
- Vague briefs that make the child guess the goal and come back with something else.
- Merging without looking, or merging a child whose summary says it failed.
- Giving several children overlapping jobs, then merging duplicates.
- Waiting in a tight loop instead of continuing your own work between waits.
