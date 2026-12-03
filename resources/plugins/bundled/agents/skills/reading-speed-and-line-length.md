---
slug: reading-speed-and-line-length
title: Reading speed and line length
summary: Keeping captions on screen long enough to read, with lines that break at natural phrases.
version: 1
---

## When to use it

When captions flash by, run to three lines, or break in the middle of a phrase. Readable captions
follow the speech closely but give the eye enough time and a sensible shape to read.

## Rules of thumb

- **Reading speed.** Aim for about 15 to 17 characters per second (spaces included) for a general
  audience; treat 20 as a ceiling. Count characters over the caption's time on screen.
- **Time on screen.** Rarely under about one second, even for one word; rarely over about six
  seconds, after which the caption feels stuck.
- **Line length.** Around 32 to 42 characters a line on wide video; fewer on vertical video.
  Two lines at most; one is better when it fits. Layout wraps by pixel width, so the real line
  length is set by `text.size` and the `safeZone`; character counts are a guide.
- **Line breaks.** Break after punctuation, or before a conjunction or preposition. Never split
  an article from its noun, a name, or a number from its unit. A bottom-heavy pair (shorter top
  line) reads more easily than the reverse.
- **Pauses.** A clear pause in speech is a good place to end a caption.

**Not available yet:** a command that reports reading speed per caption. Work it out from the
caption lines: `fin view --track t4 --detail` prints each caption's start, end and text.

## The settings that enforce it

- **At import only:** `maxChars` (characters a line, default 32), `gap` (a pause this long
  starts a new caption) and `maxDuration` (no caption longer than this) decide how
  a caption import cuts words into captions. Changing them later does not touch captions
  that already exist.
- **At layout, always:** `maxLines` (default 2), `text.*`, `background.padding` and `safeZone`.
  An edit that leaves any caption needing more lines than `maxLines` allows is refused
  (`CAPTION_OVERFLOW`), so shorten long captions before you lower it.

`fin schema param --scope style` gives each setting's range.

## Worked example

A talking-head clip has three-line captions and several that last under half a second.

```
fin view --track t4 --range 0s..60s --detail --budget 1500
fin caption split cap12 --word 6
fin caption merge cap7 cap8
fin caption set-text cap15 "We moved it to Friday"
fin style set st1 maxLines 2
fin view --track t4 --range 0s..60s --detail --budget 1500
```

Fix the existing captions first: split those that are too long at the natural break, merge cues
too short to read when they belong to one phrase, correct text where needed. Only then lower
`maxLines`; with a long caption still present it is refused. A style change applies to every
caption using it, so view the whole range again, not only the captions you edited. Caption ids
here are examples.

## What to check after

- No caption is faster than the ceiling; work it out for the shortest and the densest ones.
- No caption now spans a speaker change or a long pause because of a merge.
- Line breaks fall between phrases; look at a few on the picture with
  `fin look --at 12s,31s`.
- The words still match the speech; timing changes must not drift from it.

## Usual mistakes

- Shrinking the font to fit a long line instead of splitting the caption.
- Merging to fix speed and creating a caption that outlasts the sentence on screen.
- Holding a caption over a shot change when ending it a few frames earlier would be cleaner.
- Fixing reading speed by deleting words the speaker said. Re-time or split first.
