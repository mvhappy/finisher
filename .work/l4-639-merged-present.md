# l4-639-merged-present

## Goal
#639: a branch whose only remaining records a merge left out as present (and undos excluded
because of them) derives Merged and drops its undo stack, durably; `present` reported.

## Status
- Done: `MergeReport.present` (fin-store, omitted when empty), `fin merge` output `present`
  (cut to 20 with `presentTotal`), wire types regenerated.
- Open: the Merged derivation. A durable present mark needs a new stored record field or
  kind (a record format step under arch D39); excluding server-authored file facts is a
  heuristic. Owner decision, reported to the L4 coordinator.

## Next step
- After the owner picks an option: implement it in fin-core `history::merged` /
  `same_file` and the store's mark index, with tests (hash present -> Merged; excluded undo;
  reopen; converted branch).

## Blockers/questions
- Which option for Merged derivation (mark record vs. records-only heuristic).

## Last verification
- cargo test -p fin-store --test merge: 22 passed; cargo test -p fin --bin fin long_lists: 2 passed.
