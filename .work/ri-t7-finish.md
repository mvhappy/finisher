# ri-t7-finish: remote ingest Task 7, finishing, placement and import by location (#958)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 7: the finish (`ingest/finish.ts`),
the restart re-run of `placing` rows, the closed-project wait, the probe's hash seam, and
`server.hello` listing `ingest.*`. Base `home/ri-t6-chunks` (Tasks 5+6, not landed).

## Status
- Implemented and committed locally; not pushed (the coordinator pushes and lands).

## Next step
- Review; land after Tasks 5 and 6. Task 8 (sweeper, revoke path) serialises on `ingest/wiring.ts`.

## Blockers/questions
- None.

## Last verification
- See the feat commit's report: vitest ingest + asset tests; fin-node/fin-probe tests and clippy; gates; test-waits.
