# sp7g-b4-apply: Plan 7G Task 4 (`fin apply` with `expect.rev`)

## Goal
`fin apply <spec.json|->` as one transaction; `expectRev` on `tx.commit` refusing a moved head (Decisions 5–7).

## Status
- Done: implemented, mutants killed (plan As built note); review fixes: a moved head is `headMoved` before any edit is planned (`Builder::expect_head`), fin uses fin-store's `head_moved`, `commandOf` of a one-edit apply pinned.

## Next step
- Coordinator review and landing; Task 5 (paper edits) waits for 8C's `compose::paper_edit`.
- Document in the plan's As built note: a dry run's `expectRev` check reads the snapshot, so a lagging read (Decision 26's follower lag) can answer `headMoved` with an older head; a commit refuses locally only a snapshot head past `expect.rev` and leaves one behind it to the server.

## Blockers/questions
- none

## Last verification
- see the commit's message for this round's commands and results.
