# reframe-9x16

**Intent:** a vertical (1080x1920) version of an existing landscape edit, as a new timeline.

**Catches:** creating a timeline in another format without disturbing the original.

**Setup** (generated media): the main timeline `tl1` set to 1920x1080, holding three clips cut from
one 20 s clip `a1_<tag>` (2.5 s, 3 s and 1.7 s: 7.2 s in all) on `t1`, with linked audio on `t2`.

**Checks** (all required). `@added` is the one timeline added since setup, whatever its id or name.
- `vertical` (`timelineFormat @added 1080x1920`): the new timeline has the asked format.
- `same-length` (`duration @added = 7.2 s ± 1 frame`): the new timeline holds the same edit. It
  accepts both reasonable ways of making it: rebuilding the three clips on the new timeline, or
  showing the original timeline in it as one nested item. It refuses wrong media that changes the
  length: an empty timeline, the whole source clip (20 s), or clips cut at other lengths. An item
  count would not: a nested original is one item, and three wrong clips are three.
- `original-untouched` (`unchangedExcept [timelineAdded]`): nothing outside the new timeline
  changed; resizing `tl1` itself, editing its clips or importing new media fails.

**Known gaps:** no predicate compares two timelines' content, so any new 1080x1920 timeline
7.2 s long passes `same-length`, whatever fills it:
- a timeline of the right length built from other parts of the project's one asset (the setup
  keeps that unlikely: one asset, uneven clip lengths);
- a lone 7.2 s item of another kind: a graphic, an image, or a 7.2 s nested item showing a timeline
  that is empty.
Closing these needs a predicate in `crates/fin-eval` that compares the new timeline's content
with `tl1`'s.

**Oracle:** adds `Vertical` (1080x1920 by default), a video track on it, and `tl1` nested at 0.
Checked by hand with the rebuilt edit too (it passes) and with the whole clip, wrong cuts and an
in-place resize (they fail).
**Null solution** fails `vertical` and `same-length` (no timeline added).
