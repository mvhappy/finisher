# ri-t5-rpcs: remote ingest Task 5, the ingest.* RPCs, ownership and quotas (#956)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 5: `ingest.begin|resume|status|list|cancel`
over the session store, session-count caps (8/device, 64/server), free-disk headroom (no byte caps,
Owner decision 3), `IngestTokens` bound to {session, device}, audit rows. Base `home/ri-t3-place`.

## Status
- Implemented; review findings fixed (parallel same-file begins, `ingest.*` hidden until Task 6).
- Pushed to `home/ri-t5-rpcs`, not merged.

## Next step
- Re-review, then land after Task 3/4 (#954) lands; Task 6 builds the chunk route on `api.check`/`end`
  and removes `UNBUILT_RPCS`.

## Blockers/questions
- `scripts/check-test-waits.mjs` is not on this base.

## Last verification
- See the fix commit's report: vitest ingest + contracts, finisherd typecheck, regen, gates --fast.
