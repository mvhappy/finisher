# mute-range

**Intent:** silence everything heard between 0:04 and 0:06, and change nothing else.

**Catches:** changing an audio parameter over an exact time range and nothing else.

**Setup** (generated media): a 10 s clip `a1` on `t1` with its linked audio `c2` on `t2` (the
"speech"), and a 10 s tone `a2` as `c3` on a second audio track `t3`.

**Checks** (all required). The silence floor is `words::SILENCE_DB`, −60 dB, strictly below.
- `speech-silent` (`gainBelow t2, 4–6 s, < −60 dB`) and `tone-silent` (`gainBelow t3, ...`): one per
  audio track, because silencing only one of the two leaves sound in the range.
- `nothing-else` (`unchangedExcept {kinds: [gain], range: 4–6 s}`): the only change is gain, and
  only where it is heard inside the range. Lowering a whole clip, a track's own gain, or any other
  edit fails. Splitting the clips at 4 s and 6 s is no change by itself, so a split-and-lower
  solution passes as well as keyframes.

**Oracle:** hold keyframes on each audio item's `audio.gain`: 0 dB at 0 s, −96 dB at 4 s, 0 dB at 6 s.
Checked by hand: splitting at 4 s and 6 s and lowering the middle pieces passes; muting one track,
lowering the whole clips or lowering the tracks' own gain fails.
**Null solution** fails both `gainBelow` checks.
