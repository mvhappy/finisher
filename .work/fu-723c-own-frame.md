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
  skip is per side (defensive); her-frame neighbours' lengths are read before the base where
  nothing else meets them, or on the prev side where her `item.move` named them
  (`seen_frame::lengths`). sp4 §4.3 note carries all of it. Seeds 1-200 at 4096: 0 failures,
  floors held.

## Next step
Review; merge into `sp4c-edit-breadth`. Then close #723 citing the merges.

## Blockers/questions
- 3 placement cases in 200 seeds are still refused needlessly: ours' item moved beside a
  neighbour whose far edge bob trimmed (its length changes, its facing edge does not).

## Last verification
- 2026-11-25 (re-check 3): `cargo test -p fin-core`, `cargo test -p fin-store --test
  seen_rev`, clippy `-D warnings` on fin-core, `node scripts/gates.mjs` (56 of 56) pass;
  sweep seeds 1-200 at 4096, four runners: 0 failures. seen_rev_bench last run at
  a3d4a67b3 (~37 ms at 1024 records).
