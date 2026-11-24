# arch-350-approval-exact

## Goal
Plan Task 6 (#350): an approval covers the ops as the card showed them; a retry at an older
base is refused, not remapped (owner decision: option 1). Stacked on `arch-634-seen-on`.

## Status
- Built and verified; awaiting review and landing (after `arch-634-seen-on`).

## Next step
- Review; land after branch 1; close #350 citing the merge.

## Blockers/questions
- None. Overlap: sub-project 7 spec also changed by `wip/sp7e2-am0` (other sections).

## Last verification
- `agent-grants` #350 cases: 4 of 5 fail with the stamp dropped from the tx, 5 pass with it;
  `agent-grants`, `agent-approvals` files green; typecheck clean.
