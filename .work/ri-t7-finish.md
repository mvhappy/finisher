# ri-t7-finish: remote ingest Task 7, finishing, placement and import by location (#958)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 7: the finish (`ingest/finish.ts`),
the restart re-run of `placing` rows, the closed-project wait and the probe's hash seam
(`ingest.*` stays hidden from `server.hello` until Task 8). Base `home/ri-t6-chunks` (Tasks 5+6, not landed).

## Status
- Implemented, review findings 1–7 fixed; committed locally, not pushed (the coordinator lands).

## Next step
- Review; land after Tasks 5 and 6. Task 8 (sweeper, revoke path) serialises on `ingest/wiring.ts`.

## Blockers/questions
- None.

## Last verification
- See the feat commit's report: vitest ingest + asset tests; fin-node/fin-probe tests and clippy; gates; test-waits.
