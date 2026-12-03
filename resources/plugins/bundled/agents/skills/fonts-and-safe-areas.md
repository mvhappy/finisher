---
slug: fonts-and-safe-areas
title: Fonts and safe areas
summary: Pinning the caption font so text measures the same everywhere, and keeping it clear of platform interfaces.
version: 1
---

## When to use it

When captions or titles show as unmeasured, when a font must change, or when text sits under a
platform's buttons and labels on vertical video.

## Fonts

A caption is measured with the exact font file it will render with, so fonts are pinned per
project by their file's hash. A caption whose font is not pinned is marked
`(unmeasured: font unpinned)` in `fin view`, and its size and line breaks cannot be checked.

- `fin fonts ls --catalog`: the font catalogue; `fin fonts ls --pinned`: this project's pins.
- `fin fonts pin Inter --weight 700`: pins a catalogue face; `--italic` and `--asset a9` (a font
  file you added) are the other choices.
- `fin fonts status`: whether each font file is on this server.
- `fin style set st1 text.family Inter` and `fin style set st1 text.weight 700`: point the style
  at the face you pinned.

## Safe areas

On vertical platforms parts of the frame are covered by the interface: buttons down one side,
captions and names along the bottom. The style's `safeZone` picks the area captions are laid out
in (`tiktok`, `reels`, `shorts`, `generic-9x16`, `generic-16x9`); `position.anchor` (`top`,
`middle`, `bottom`) and `position.offset` (a fraction of the zone's height) place the caption
inside it.

## Worked example

Captions for a vertical cut sit low and some are unmeasured.

```
fin view --track t4 --range 0s..20s --budget 800
fin fonts ls --pinned
fin fonts pin Inter --weight 700
fin style set st1 text.family Inter
fin style set st1 safeZone reels
fin style set st1 position.offset 0.15
fin eval frame --at 6s
fin look --at 6s,14s --size 540x960
```

The frame plan shows the measured layout at a time; the looked-at frames show the captions on the
picture. Check a frame with the longest caption, not just the first.

## What to check after

- No caption in `fin view` is still unmeasured.
- Text sits inside the chosen zone on the longest lines, and does not cover faces or on-screen
  text in the shots it plays over.
- Titles and graphics on other tracks keep clear of the same zone.
- The same face is used everywhere; one stray override can bring back the old font.

## Usual mistakes

- Choosing a font family the catalogue does not have, or pinning a weight the style does not use.
- Using the 16:9 zone on a vertical timeline, or the reverse.
- Moving captions up so far that they cover the speaker's mouth.
- Judging placement on one frame. Faces and on-screen text move; check several.
