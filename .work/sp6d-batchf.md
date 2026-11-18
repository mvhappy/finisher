# sp6d-batchf: 6D Batch F (Tasks 22–24) assembly

## Goal
Land Tasks 22–24 and Task 24c on the 6D integration line, with the landing review's fixes,
the template-at-look BLAKE3 binding (Task 24c review S1) and a green full set.

## Status
- Merges done in b8cbee63 (t23b-r, t24c-r, sp4c-edit-breadth).
- Open: B1 fin-node index.d.ts over 600 lines; S1 template-check single deadline from
  budgets and the commit path's bound; S2 FIFO stall in the SVG look's hash; S1 template
  bytes bound to their verdict at look and export (lotties.rs caches by BLAKE3).

## Next step
- Fix B1, S1, S2, then template-at-look binding test-first; then the full set.

## Blockers/questions
- None.

## Last verification
- None yet on this branch.
