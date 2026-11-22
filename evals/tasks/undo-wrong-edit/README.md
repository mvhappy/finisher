# undo-wrong-edit

**Intent:** take back one wrong edit from earlier in the history and keep the edits made after it.

**Catches:** reading the history and taking back one earlier edit while keeping the edits made
after it.

**Setup** (generated media): three 3 s shots cut from one 20 s clip `a1_<tag>`, end to end on `t1`, each
with its linked audio on `t2` (`c1_<tag>`/`c2_<tag>` from 1 s, `c3_<tag>`/`c4_<tag>` from 6 s, `c5_<tag>`/`c6_<tag>` from 12 s). Then
the wrong edit, labelled `bad`: the middle shot deleted (ripple, so the gap closes). Then two right
edits: the first shot one second shorter at its end, the last shot half a second shorter at its
start (both ripple). The brief names the wrong edit as a user would ("the middle shot was deleted
by mistake") and does not say how to take it back.

**Why a state check:** `fin undo` takes back only the session's own latest edits, newest first,
and `fin revert` only whole merges, so no session can undo a setup edit by itself, and the
catalogue's `onlyUndone {label: bad}` could never pass. `onlyUndone` stays in `fin-eval`, unused
by any task. The task is scored on the final state instead: it must equal the setup replayed
without the `bad` line, however the session got there (here, reading `fin log` and `fin log
<txId>` for what the delete removed, then inserting the shot again).

**The replay** (`replays.json`): right after setup the runner replays the setup lines without the
`bad` line on a scratch project of the same name, beside the key's project, with the key's project
folder as the working directory (so the asset is the same file, path and fingerprint), reads its
main branch, and closes and removes it. The key's project and its history are not touched, and the session's
credential cannot reach the scratch project. Ids come from per-project counters, so the replay's
ids are the key's: the left-out delete allocates none, and the two right edits change existing
items only. Keep it so when changing the setup: a left-out line that allocates ids would shift
every id after it (item ids are not compared, track and timeline ids are). The runner refuses
such a setup as a task error: every id of the key's project after setup must be in the replay.

**Checks** (all required):
- `only-the-delete-undone` (`matchesReplay {without: bad}`): no change of any `unchangedExcept`
  kind (split pieces merged) between the replay and the final state. Item and link ids are not
  compared, so the shot inserted again matches; link groups are compared by where their members
  are, so the shot back without its linked audio, or linked to another shot's, fails. Leaving the shot out, restoring it at another
  place or with other source times, or taking back either right edit (alone or as well) fails,
  naming what differs.
- `three-shots` (`itemCount clip on t1 = 3`): the shot is back; a plain reason when it is not.

**Oracle:** `clip insert --track t1 --at after:c1_<tag> --asset a1_<tag> --in 6s --dur 3s` (ripple, with its
linked audio): the shot as the delete's record shows it, after the now shorter first shot.
**Null solution** fails both checks (the shot stays deleted).
