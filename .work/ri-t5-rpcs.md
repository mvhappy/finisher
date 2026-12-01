# ri-t5-rpcs: remote ingest Task 5, the ingest.* RPCs, ownership and quotas (#956)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 5: `ingest.begin|resume|status|list|cancel`
over the session store, session-count caps (8/device, 64/server), free-disk headroom (no byte caps,
Owner decision 3), `IngestTokens` bound to {session, device}, audit rows. Base `home/ri-t3-place`.

## Status
- Implemented and verified locally; pushed to `home/ri-t5-rpcs`, not merged.

## Next step
- Review, then land after Task 3/4 (#954) lands; Task 6 builds the chunk route on `api.check`/`end`.

## Blockers/questions
- `server.hello` now lists `ingest.*` though the chunk route is Task 6: land 5 and 6 together.
- `scripts/check-test-waits.mjs` is not on this base (ran integration's copy).

## Last verification
- vitest apps/finisherd/test/ingest + contracts audit/ingest + chain/protocol/handlers-assembly/
  device-roots/tx-dry-run/preview wire: pass; finisherd typecheck clean; regen no diff.
