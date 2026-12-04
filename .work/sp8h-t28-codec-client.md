# sp8h-t28-codec-client

## Goal
Plan 8H Task 28 (#1089): the `codec.*`/`demux.*` client in the media worker over `fin-shm` rings,
the SDK's codec module, the `codec-echo` fixture, tests `crates/fin-workers/tests/codec_plugin.rs`.

## Status
- Protocol (`fin-plugin-api` `protocol/codec.rs`), SDK (`fin-plugin-sdk` `src/codec.rs`), fixture
  (`crates/fin-plugin-test/fixtures/codec-echo`), client (`fin-workers` `media/codec_plugin/`) done and pushed.

## Next step
- Review, then land (not by this lane); settle the sandbox question below before T31.

## Blockers/questions
- Sandbox: `fin-sandbox` `grants/helper.rs` lets a helper read only under `in/`, so the helper's read grant of the worker's request ring (`out/codec-<id>.requests`) is refused under the `worker` profile; tests run unsandboxed. Needs a decision (allow single-file reads under `out/` for helpers?) before T31 wires the kind.

## Last verification
- codec_plugin 7/7, fin-plugin-api/sdk/echo tests, clippy -D warnings, fmt --check, regen x2 (no diff), pnpm gates 65/65: green.
