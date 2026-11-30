# fu-1023-rederive-flake

Goal: #1023, reviews-rederive tests wait on the load pass's own completion (`startReviews().passes`), not a 150 ms quiet period.

Status: fix verified; ready to merge into sp4c-edit-breadth.

Next step:
- Merge into sp4c-edit-breadth; close #1023 citing the merge commit.

Blockers/questions: none.

Last verification: delayed-rederive repro (before fails 64 vs 66 3/3, after passes 3/3), strict 10/10, loaded 20/20, finisherd typecheck, gates.
