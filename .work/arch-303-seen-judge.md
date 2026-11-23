# arch-303-seen-judge

## Goal
Task 2 of `docs/superpowers/plans/2026-11-23-arch-seen-rev.md` (D41, #303): the seen-rev
judgment in `fin-core` (`rebase::seen`), pure, for Task 3's store to call.

## Status
- Built: `rebase/seen.rs` (`Window`, `seen_conflicts`, `remap_conflict`, `Since`,
  `SeenWindow`), `rebase/seen_pos.rs` (addresses before the base), `rebase/seen_end.rs`
  (a track end moved with no shift: review fix), reasons
  `CHANGED_SINCE_SEEN`, `MOVED_SINCE_SEEN`, `SEEN_TOO_OLD`, `engine::own_frame`,
  `Rebased.own`; tests `crates/fin-core/tests/seen_rev.rs`.
- Interface differs from the plan's block: `Window` carries `base: &Project` (the readers
  `anchors`/`places` need the base frame).

## Next step
- Review fixes done; Batch 1 Codex review with Tasks 1 and 3, then merge into `sp4c-edit-breadth`.
- Task 3 calls `seen_conflicts` with `Window { base, before, after }` and, for a stale tx,
  `remap_conflict(tx_id, canonical sent ops, rebased.tx.ops, after)`.
- Task 3: pass the project at `w` in `Window` to make the track-end rule exact (today a lift
  or move of a non-last item refuses an append; refuses more, never less).

## Blockers/questions
- `Since`/`SeenWindow` are not in the schema export yet (the D51 plan registers them).
- Known limits (refuse more, never less): an overwrite append (no shift) followed by a ripple
  append before the base reads as a move of the track end; a lift, move or slide anywhere on
  the track before the base refuses an append (`seen_end`: diffs hold no extents, so the end
  at `seenRev` cannot be rebuilt; an exact rule needs the project at `w` from the store).

## Last verification (2026-11-23)
- Pass (after review fixes): `cargo test -p fin-core --test seen_rev` (35),
  `cargo test -p fin-core` (1158), `cargo clippy -p fin-core --all-targets -- -D warnings`,
  `cargo fmt --check`, `node scripts/check-file-size.mjs`.
- `node scripts/gates.mjs`: 46 of 50 pass. Not run to the end, environment only: disk full
  (generated types, registry), third_party submodules absent (native deps, clippy of the
  media crates). Rerun the gates on a machine with the submodules before merging.
