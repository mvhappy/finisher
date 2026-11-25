# fu-714-seen-follow

**Goal:** #714: the seen-rev judge maps ours' positions back through our own records' shifts
only (`seen_pos::back`); `follow` treated a put-back onto an emptied track as an append and
jumped to the old end, hiding another author's change at ours' place.

**Status:** fixed (`follow` removed); regression test with control in `seen_rev_pos.rs`;
the two oracle cases with an own delete and its undo re-pinned as Refused.

**Next step:** review and merge; then fu-702-oracle-linked (rebased onto this branch).

**Blockers/questions:** none.

**Last verification:** see the branch head's commit message.
