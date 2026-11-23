# arch-303-seen-judge

## Goal
Task 2 of `docs/superpowers/plans/2026-11-23-arch-seen-rev.md` (D41, #303): the seen-rev
judgment in `fin-core` (`rebase::seen`), pure, for Task 3's store to call.

## Status
- Built: `rebase/seen.rs` (`Window`, `seen_conflicts`, `remap_conflict`, `Since`,
  `SeenWindow`), `rebase/seen_pos.rs` (addresses before the base), reasons
  `CHANGED_SINCE_SEEN`, `MOVED_SINCE_SEEN`, `SEEN_TOO_OLD`, `engine::own_frame`,
  `Rebased.own`; tests `crates/fin-core/tests/seen_rev.rs`.
- Interface differs from the plan's block: `Window` carries `base: &Project` (the readers
  `anchors`/`places` need the base frame).

## Next step
- Review (Batch 1 Codex review with Tasks 1 and 3), then merge into `sp4c-edit-breadth`.
- Task 3 calls `seen_conflicts` with `Window { base, before, after }` and, for a stale tx,
  `remap_conflict(tx_id, canonical sent ops, rebased.tx.ops, after)`.

## Blockers/questions
- `Since`/`SeenWindow` are not in the schema export yet (the D51 plan registers them).
- Known limit: an overwrite append (no shift) followed by a ripple append before the base
  reads as a move of the track end (refuses more, never less).

## Last verification (2026-11-23)
- Pass: `cargo test -p fin-core --test seen_rev` (22), `cargo test -p fin-core` (1145),
  `cargo clippy -p fin-core --all-targets -- -D warnings`, `cargo fmt --check`.
- `node scripts/gates.mjs`: 46 of 50 pass. Not run to the end, environment only: disk full
  (generated types, registry), third_party submodules absent (native deps, clippy of the
  media crates). Rerun the gates on a machine with the submodules before merging.
