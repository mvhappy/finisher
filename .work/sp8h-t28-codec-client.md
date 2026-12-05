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
- Review round 2, then land (not by this lane).

## Blockers/questions
- None.

## Last verification
- See the round-2 commit message; rerun `codec_plugin`, fin-sandbox lib/profiles, helpers.test.ts.
