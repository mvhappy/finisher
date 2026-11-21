# sp7g-b4-apply: Plan 7G Task 4 (`fin apply` with `expect.rev`)

## Goal
`fin apply <spec.json|->` as one transaction; `expectRev` on `tx.commit` refusing a moved head (Decisions 5–7).

## Status
- Implemented and committed (feat commit); mutants killed (plan As built note).

## Next step
- Full set: fmt, clippy, workspace tests, pnpm test, gates, e2e, sandbox:suite; overlap check before each push.

## Blockers/questions
- none

## Last verification
- fin unit, cli_apply, agent_paths, fin-store expect_rev, fin-node meta: PASS.
