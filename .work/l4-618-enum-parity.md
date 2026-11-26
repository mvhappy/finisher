# l4-618-enum-parity

## Goal
#618: contracts' Harness/Weights/ApprovalKind (and Mode, CostBasis on the same journal path) come from fin-core's generated schemas; ApprovalDecision's subset is pinned.

## Status
- Done; awaiting the coordinator's review and merge into sp4c-edit-breadth.

## Next step
- Coordinator: review, merge, close #618 citing the merge commit.

## Blockers/questions
- None.

## Last verification
- pnpm regen ok; contracts vitest 229 pass; core-types vitest 26 pass; tsc contracts and finisherd clean.
- finisherd journal tests: only pre-existing failures (also on the base), none from this change.
