# fu-723c-own-frame

## Goal
#723 cause C (placement 57, 198): below a record of ours' author, or an earlier op of ours,
the judge reads an overwrite's span end and a trim's or slide's neighbours in her frame.
B and A are merged into `sp4c-edit-breadth`; this branch has it merged in.

## Status
- Span ends read back with `Assoc::Before` (`seen_pos::back_as`, `seen_frame::span_end`).
- Neighbour read: the design judge's three conditions (`seen_frame::pass`, `Plan::beside`),
  replacing "off its place, not put back" (own slide, its undo, move away and back).
- Span end inside an earlier insert of ours reads the range's edge (`Mapping::map_edge`);
  skip is per side. sp4 §4.3 note carries the three conditions and both. Seeds 1-200 at 4096: 0 failures, floors held.

## Next step
Review; merge into `sp4c-edit-breadth`. Then close #723 citing the merges.

## Blockers/questions
- Case 14 (`an_item_taken_on_one_side_is_still_read_on_the_other`) is ignored: per-side
  skip cannot refuse it; it needs her-frame neighbours read wherever they lie (wider gap).

## Last verification
- 2026-11-25: `cargo test -p fin-core`, `cargo test -p fin-store --test seen_rev`, clippy
  `-D warnings` on fin-core, `node scripts/gates.mjs` (56 of 56) pass; seen_rev_bench
  unchanged (1024 records ~37 ms, 4096 ~150 ms).
