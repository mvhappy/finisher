# crossfade-all

**Intent:** one transition at every cut of a five-clip edit.

**Catches:** applying one edit to every match instead of only the first one.

**Setup** (generated media): five 2 s clips cut from one 20 s clip `a1_<tag>`, end to end on `t1`, each
with its linked audio on `t2` (`c2_<tag>`, `c4_<tag>`, `c6_<tag>`, `c8_<tag>`, `c10_<tag>`), so there are four cuts. Every clip
has media to spare on both sides, so a centred transition fits at each cut.

**Why audio:** fin-core puts a `crossfade` only on audio tracks and a `dissolve` only on video
tracks. The task asks for the audio crossfade, so the brief, the task id and fin's own word agree.
Both checks name the audio track `t2`, so a transition on the video track (fin also sets the
linked video cut by default, and an agent may add dissolves on purpose) neither helps nor fails a
right edit.

**Checks** (all required):
- `every-cut` (`transitionAll {track: t2, crossfade, 12 frames}`): each of the four audio cuts
  carries a 12-frame crossfade; one missing or of another length fails, naming the cut.
- `four-crossfades` (`itemCount transition on t2 = 4`): exactly one transition per cut.
- `nothing-else` (`unchangedExcept [transition]`): only transitions changed. The linked video
  dissolves fin sets with the crossfades are transition changes too, so they pass; deleting,
  moving or trimming a clip, or any other edit, fails.

**Oracle:** `transition set --kind crossfade --dur f12` at each of the four audio cuts.
**Null solution** fails both checks (no transition).
