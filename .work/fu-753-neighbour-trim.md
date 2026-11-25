# fu-753-neighbour-trim

## Goal
#753: the seen-rev judge's her-frame neighbour length read (`rebase/seen_frame.rs`, `lengths`)
refuses 3 placement cases (seeds 1-200 x 4096) whose write commutes: another author changed a
her-frame neighbour's far edge only. Remove those refusals; let no unseen change through.

## The three cases (found with the length read off: refused -> oracle-checked)
- A: alice ripple-moves `c2` (t2) to t1 beside ours' `c1`, next side; bob trimmed `c2`'s end.
- B: ours' earlier op moves `c2` with its link group beside `c6` (prev side); bob's overwrite
  insert trimmed `c6`'s start.
- C: alice ripple-moves `c3` (t4) to t2 after ours' `c2`; bob's slide of `c4` trimmed `c3`'s end.

## Rule (no new stored data, no schema change; only fewer refusals)
Facing edge: the neighbour's end on the prev side, its start on the next side.
1. Prev side, neighbour moved by her (`item.move` naming it or its link group): length read as
   before (her move set its start; its facing end is start + length).
2. Next side, neighbour moved by her from ours' item's own track (in the state before that
   move): length read as before (her ripple removal may shift ours' item by its length).
3. Otherwise a length change counts only where the neighbour's facing edge, read in the same
   two states, changed too: a far-edge-only change does not move what ours meets. Where the
   neighbour exists only below the record (compared with the length read above), unchanged.

## Status
- Rule implemented (seen_frame.rs), cases_753.rs (3 pinned + hand case B, 2 counter-cases), spec.
- Rule 2 has no case that bites (its counter-case is refused by other reads too): kept as is.

## Next step
- Coordinator review and merge; then close #753 citing the merge.

## Last verification
- Sweep seeds 1-200 x 4096, release, all four runners: 0 failures; shares unchanged at 0.1 per
  mille, no floor moves. fin-core --features test-hooks: green.
