---
slug: review-notes
title: Review notes
summary: Writing notes an editor can act on: where, what, why it matters, the smallest fix, defect or taste.
version: 1
---

## When to use it

When you judge whether an edit does what was asked, and when you hand problems to an editor or a
fixer. A note is only useful if someone can find the spot and act on it without asking you.

## Before the notes

Read the request and write down, in a few checkable points, what success looks like ("intro
under 15 s", "no music under the quote", "captions on every line of speech"). Then walk the
branch under review against those points: its timeline, its history and the items it touched.

## What a note holds

1. **Where:** timeline, track, item and time, e.g. `tl1 / A1 / c12 at 00:41.2`.
2. **What is wrong,** in one sentence a viewer would recognise.
3. **Why it matters** to the viewer or to the request.
4. **The smallest change that would fix it,** named as an edit, not as a feeling.
5. **Defect or taste.** A defect is objectively wrong (a gap, a clipped word, a level jump, a
   caption over a face). Taste is a choice someone could reasonably make differently. Say which.

Example:

> **Defect.** tl1 / V1, c8 at 00:41.2: the cut lands in the middle of "really", so the word is
> clipped. Viewers hear a stumble. Fix: extend c8's end by about 0.3 s with a roll, so the next
> clip starts on the breath.

## The commands

- `fin view --range 38s..45s --detail --budget 600` and `fin listen --from 38s --to 45s`: confirm
  each problem before you write it.
- `fin look --at 41.2s`: a frame, for picture notes.
- `fin review ls` and `fin review show r1`: the review item, its change list and its comments.
- `fin review comment r1 "Defect: the cut clips the word at 41.2 s" --at 41.2s`: attaches a note
  to a review item; `--tx` attaches it to one of the item's transactions. Commenting needs the
  `draft` mode (or `auto`); a critic starts in `plan`, where it cannot comment.

**Not available yet:** a separate note command. In `plan` mode, or when there is no review
item, your notes go into your final summary as a list.

Review ids are ULIDs; `r1` here is only an example.

## Worked example

```
fin review show r1
fin view --branch edit-intro --range 0s..20s --detail --budget 1000
fin listen --branch edit-intro --from 0s --to 20s
fin review comment r1 "Defect: music stays at full level under the quote at 6 s; duck it about 10 dB" --at 6s
```

The last line works in `draft`; in `plan`, put the same note in your summary.

## What to check after

- Every note names a place someone can jump to.
- Defects and taste are labelled and ordered: defects first, worst first.
- If the edit is fine, the summary says so and lists what you checked.
- Anything you could not judge names what you would need to see.

## Usual mistakes

- Vague notes ("pacing feels off") with no place and no fix.
- Padding the list with taste to look thorough.
- Judging intentions instead of the result on the timeline.
- Changing the edit yourself when your mode only allows notes, or commenting from `plan`.
- Repeating one problem once per clip; group it and give the ranges.
