# arch-350-approval-exact

## Goal
Plan Task 6 (#350): an approval covers the ops as the card showed them; a retry at an older
base is refused, not remapped (owner decision: option 1). Stacked on `arch-634-seen-on`.

## Status
- Built; rebased on `arch-634-seen-on` (own-records rule); review item 5 case added.
- Lands after #634 (order: Task 7, #634, Task 6, Task 8).

## Next step
- Review; land after branch 1; close #350 citing the merge.

## Blockers/questions
- None. Overlap: sub-project 7 spec also changed by `wip/sp7e2-am0` (other sections).

## Last verification
- Rebased on `20d52c50d` (merged with Task 7a): `agent-grants` + `agent-approvals` 48 passed; typecheck clean.
