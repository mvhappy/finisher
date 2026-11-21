# sp7g-b4-apply: Plan 7G Task 4 (`fin apply` with `expect.rev`)

## Goal
`fin apply <spec.json|->` as one transaction; `expectRev` on `tx.commit` refusing a moved head (Decisions 5–7).

## Status
- Done: implemented, mutants killed (plan As built note), full set green on the merged tree.

## Next step
- Coordinator review and landing; Task 5 (paper edits) waits for 8C's `compose::paper_edit`.

## Blockers/questions
- none

## Last verification
- fmt, clippy, workspace tests (FIN_REQUIRE_SERVER=1), pnpm test, gates (50/50), e2e, sandbox:suite: PASS.
