---
slug: captions-and-styles
title: Captions and styles
summary: Editing caption text and timing, and keeping one look through project styles rather than cue by cue.
version: 1
---

## When to use it

When captions need fixing (a misheard word, a cue that runs long, a line that breaks badly) or
when the project needs one consistent caption look. Captions exist so people can follow what is
said: change their words only to correct a clear error.

## How captions are built

- Captions are items (`cap1`, `cap2`…) on a caption track, each holding timed words and a style.
- A style (`st1`…, or a built-in such as `preset:clean`, `preset:bold`, `preset:subtitle`,
  `preset:punch`) carries the font, size, colours, position, safe zone, line limits and
  animation. `fin style ls` lists presets and project styles and who uses them.
- `fin schema param --scope style` lists every style setting with its range and default.

## The commands

- `fin caption set-text cap4 "We shipped it on Friday"`: replaces the text; the words are
  re-timed across the caption.
- `fin caption split cap4 --word 5`: cuts before word 5 (counting from 0).
- `fin caption merge cap4 cap5`: joins two neighbouring captions.
- `fin style add --name Talk --from preset:subtitle --set text.size=56px`: a project style
  based on a preset.
- `fin style set st2 text.size 52px`: changes a setting for every caption using the style.
  Layout settings (`text.*`, `background.padding`, `safeZone`, `maxLines`) apply at once;
  `maxChars`, `gap` and `maxDuration` only shape the next `caption import`.
- `fin caption style cap4 st2`: gives one caption a style; `--set` replaces that caption's
  overrides, `--clear` drops them.

## Worked example

The captions mix two looks and a few overrides. Make them all one project style.

```
fin style ls
fin view --track t4 --detail --budget 1500
fin style add --name Talk --from preset:subtitle --set text.size=56px --set position.anchor=bottom
fin caption style cap1 st3 --clear
fin caption style cap2 st3 --clear
fin eval frame --at 4s
fin look --at 4s --size 540x960
```

Use the style id the add returned (here `st3`). The frame plan shows how the caption is laid
out at that time, measured with the pinned font; the frame shows how it reads on the picture.

## What to check after

- Every caption on the track uses the style you meant; `fin style ls` shows each style's users.
- No caption is refused or flagged as overflowing; long lines need a split, not a smaller font.
- Captions still start and end with the speech after any text change.
- Speaker marks, case and punctuation habits are the same everywhere.

## Usual mistakes

- Styling cue by cue with `--set` when a style change would carry it; overrides drift apart.
- "Fixing" wording that is just how the person speaks. Correct mishearings, not grammar.
- Changing a style that other tracks or timelines also use without checking its users.
- Merging captions across a speaker change or a long pause.
- Reporting changes without counts. Group them: timing, line breaks, style; give a few examples,
  and list words that look misheard but were left for the person to decide.
