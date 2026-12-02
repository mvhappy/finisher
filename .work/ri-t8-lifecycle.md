# ri-t8-lifecycle: remote ingest Task 8, expiry, revocation, unknown projects, start sweep (#959)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 8: the sweeper (`ingest/sweep.ts`),
revocation inside `revokeDevice`, the start sweep, and the Advertising step moved from Task 7
(`server.hello` lists `ingest.*`). Base: `ri-t7-finish` merged with integration (queued).

## Status
- Implemented and committed locally; not pushed (the coordinator lands).

## Next step
- Review; land after Task 7.

## Blockers/questions
- None.

## Last verification
- See the feat commit's report: vitest ingest + revoke/env/audit tests; gates; test:gates; test-waits.
