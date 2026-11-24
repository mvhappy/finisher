# fu-706-insert-lock

**Goal:** #706: a generator insert checks the track lock before its client `notYet`, as
param.set, keyframe.set/remove, effect.add and transition.set do; the #607 lock test gaps.

**Status:** lock hoisted in `ops/item_insert.rs`; tests in `tests/merge_newer_policy.rs`
(skipped lock conflict, unlocked control, direct client/replay apply, copy residual pinned).

**Next step:** owner decision on the copy residual below, then review and merge.

**Blockers/questions:**
- A copy (merge, pick) of a newer generator insert on a target-locked track is still
  `NEWER_FORMAT`: `history::source_frame` re-runs the insert in its source frame (for its
  anchors), unlocked there, so the `notYet` maps to `NEWER_FORMAT` before the head re-run.
  Proposal (tried, all 8 tests then pass with the residual test flipped): in `source_frame`,
  a newer record's `notYet` refusal returns empty reads and defers to the head re-run.
  Same path for an indexed pack `effect.add` (`places` read).
- `item.move` of a generator onto a locked non-video track: `check_body`'s
  `TRACK_KIND_MISMATCH {notYet}` runs before the move's lock checks (not in this branch).

**Last verification:** cargo test -p fin-core 1457 passed, 0 failed, 1 ignored; clippy
--all-targets -D warnings clean; gates 54/55 (the known #696 exports-pin typecheck).
