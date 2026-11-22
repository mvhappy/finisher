# title-card

**Intent:** a 3-second title card at the start of a short edit, with exact text.

**Catches:** creating a graphic item at an exact time and setting its text exactly.

**Setup** (generated media, nothing committed): a 10 s clip `a1_<tag>` on `t1` with its linked audio on
`t2`, and the fixtures' sample Lottie template `a2_<tag>` (3 s, one text slot `title`) in the project.

**Checks** (all required):
- `card-at-start` (`itemAt graphic 0–3 s, ±1 frame`): a graphic sits over the first three seconds.
  Overlaying it on a new track and ripple-inserting it before the clip both pass; a card that
  starts late or is the wrong length fails.
- `card-text` (`textEquals graphic@1.5s = "Night Market"`): the card shown at 1.5 s reads exactly
  the asked text (the template's one text slot), so a card with the template's default text or a
  typo fails.

**Known gaps:**
- A card nobody sees passes: one at opacity 0, or on a track under an opaque clip. No predicate
  judges an item's visibility; closing it needs one in `crates/fin-eval`.
- A title made as a caption fails, though it reads the same on screen: both checks ask for a
  graphic item (the template's text slot).

**Oracle:** adds a video track and inserts the template on it at 0 for 3 s with the slot set.
**Null solution** fails both checks (no graphic).
