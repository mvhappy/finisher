# ri-t6-chunks: remote ingest Task 6, the chunk route PUT/HEAD /ingest/<sessionId> (#957)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 6: the chunk route on both
listeners (`ingest/http.ts`, `upgrade.ts`'s `ingest` handler). `ingest.*` stays hidden from
`server.hello` (`UNBUILT_RPCS`) until Task 7. Base `home/ri-t5-rpcs` (Task 5, queued).

## Status
- Review findings B1–B3, O1, O2, O4 fixed; pushed to `home/ri-t6-chunks`, not merged (waits on Task 5, #956).

## Next step
- Re-review; land after Task 5. Task 7 wires `onPlacing` and removes `UNBUILT_RPCS`; Task 8 uses `IngestFlights.cut`.

## Blockers/questions
- None.

## Last verification
- See the fix commit's report: vitest ingest + contracts + listener tests; finisherd typecheck; regen; gates; test-waits.
