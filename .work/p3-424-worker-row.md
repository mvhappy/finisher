# p3-424-worker-row

## Goal
#424: the worker row on Linux (owner 2026-11-23, option 1).

## Status
- Software-fallback test (media_sandbox); spec 7 §25.3/§25.4 and plan Task 19 record the
  owner answer; follow-up #506; READY gains (Worker, Linux).

## Next step
- Targeted checks with the row on (fin-sandbox, fin-workers sandbox suites, finisherd job
  tests, gates, e2e sandbox); review; land; close #424.

## Blockers/questions
- None.

## Last verification
- media_sandbox 11 ok (FIN_REQUIRE_GPU=1 FIN_REQUIRE_LANDLOCK=1, lavapipe), incl. the fallback.
