# mute-range

**Intent:** silence everything heard between 0:04 and 0:06, and change nothing else.

**Catches:** changing an audio parameter over an exact time range and nothing else.

**Brief:** the user's constraint is stated (every clip keeps its place and its full length; only
4–6 s goes silent), but not how to meet it.

**Setup** (generated media): a 10 s clip `a1_<tag>` on `t1` with its linked audio `c2_<tag>` on `t2` (the
"speech"), and a 10 s tone `a2_<tag>` as `c3_<tag>` on a second audio track `t3_<tag>`.

**Checks** (all required). The silence floor is `words::SILENCE_DB`, −60 dB, strictly below.
- `speech-silent` (`gainBelow t2, 4–6 s, < −60 dB`) and `tone-silent` (`gainBelow t3_<tag>, ...`): one per
  audio track, because silencing only one of the two leaves sound in the range.
- `nothing-else` (`unchangedExcept {kinds: [gain], range: 4–6 s}`): the only change is gain, and
  only where it is heard inside the range. Lowering a whole clip, a track's own gain, or any other
  edit fails. Splitting the clips at 4 s and 6 s is no change by itself, so a split-and-lower
  solution passes as well as keyframes.

**Oracle:** hold keyframes on each audio item's `audio.gain`: 0 dB at 0 s, −96 dB at 4 s, 0 dB at 6 s.
Checked by hand: splitting at 4 s and 6 s and lowering the middle pieces passes; muting one track,
lowering the whole clips or lowering the tracks' own gain fails.
**Null solution** fails both `gainBelow` checks.

**Known gaps:**
- A solution that silences the range by cutting fails `nothing-else` (an item change): splitting
  at 4 s and 6 s and lift-deleting the middle pieces leaves the range silent but removes media,
  which the brief rules out. It fails for that stated reason, not by sound.
- A fade into or out of the silence that starts outside 4–6 s (to soften the edges) changes what
  is heard outside the range, so it fails `nothing-else` too, though a listener might accept it.
  A fade inside the range passes. No check judges "silent enough at the edges" by ear.
