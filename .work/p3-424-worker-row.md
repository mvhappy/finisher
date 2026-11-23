# p3-424-worker-row

## Goal
#424: the worker row on Linux (owner 2026-11-23, option 1).

## Status
- READY has (Worker, Linux). An auto GPU that gives no device falls back to the software
  adapter (softwareFallback). Suites follow the host mechanism. Spec 6 and spec 7 §25 updated.

## Next step
- Run the checks that were stopped (disk was under 25 GB free): fin-workers media_sandbox and
  host_sandbox (FIN_REQUIRE_GPU=1 FIN_REQUIRE_LANDLOCK=1), clippy for fin-sandbox, fin-workers
  and fin-node, vitest on jobhost/server/jobs, e2e auth sandbox look. Then review, land, close #424.

## Blockers/questions
- Disk: the build host had 20 GB free at the stop.

## Last verification
- fin-compositor test and clippy ok; fin-sandbox spawner_linux and status ok;
  check-generated-types and check-file-size ok.
