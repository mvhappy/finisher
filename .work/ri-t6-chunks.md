# ri-t6-chunks: remote ingest Task 6, the chunk route PUT/HEAD /ingest/<sessionId> (#957)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 6: the chunk route on both
listeners (`ingest/http.ts`, `upgrade.ts`'s `ingest` handler), `UNBUILT_RPCS` removed so
`server.hello` lists `ingest.*`. Base `home/ri-t5-rpcs` (Task 5, queued).

## Status
- Implemented; pushed to `home/ri-t6-chunks`, not merged (waits on Task 5, #956).

## Next step
- Review; land after Task 5. Task 7 wires `onPlacing` (the finish); Task 8 uses `IngestFlights.cut`.

## Blockers/questions
- None.

## Last verification
- vitest ingest + contracts 348 pass; finisherd typecheck; regen no drift; gates; test-waits.
