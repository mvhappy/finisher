# l4-618-enum-parity

## Goal
#618: contracts' Harness/Weights/ApprovalKind (and Mode, CostBasis on the same journal path) come from fin-core's generated schemas; ApprovalDecision's subset is pinned.

## Status
- Registered Weights/ApprovalKind in export_schema.rs; codegen ROOTS gain the five enums; contracts import the generated schemas.
- agent-wire-enums.test.ts pins identity, runtime parity with fin-core.schema.json, and the ApprovalDecision subset.

## Next step
- Regenerate, run contracts/core-types tests and finisherd typecheck, commit, push.

## Blockers/questions
- None.

## Last verification
- New test failed before the change (5/6), as expected.
