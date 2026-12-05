# sp8h-t28-codec-client

## Goal
Plan 8H Task 28 (#1089): the `codec.*`/`demux.*` client in the media worker over `fin-shm` rings,
the SDK's codec module, the `codec-echo` fixture, tests `crates/fin-workers/tests/codec_plugin.rs`.

## Status
- Client, SDK module, protocol and fixture done (5f6d5549c); review round 1's five blockers fixed:
  sandbox grants (codec helper reads its request ring only, worker and plugin profiles, Linux),
  single `media:file` source, header-bounded batches and errors, terminal sessions on backend
  error, demux metadata checks and broken-link-first.

## Next step
- Verify round-2 fixes (verify script: codec_plugin, fin-sandbox lib/profiles/escape_worker_linux,
  SDK/api/echo/jobs, fin-node check, clippy, fmt, regen x2, tsc, helpers.test.ts, gates), then review round 3.

## Blockers/questions
- None.

## Last verification
- Round 1 (1b8ed4ff2): all green. Round 2 fixes: NOT verified (heavy run killed after 2 h in queue).
