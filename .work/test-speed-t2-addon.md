# test-speed-t2-addon (TEST-SPEED Task 2, #852)

## Goal
Cut "edit fin-core, run one vitest file" time spent rebuilding the fin-node test addon.

## Status
- Kept: `build:test` builds fin-workers and fin-sandbox-exec in one cargo call (203 -> 175 s median).
- Dropped: all three in one call (unifies fin-fonts `fetch` into the test fin-workers).
- Dropped: workers built for napi's `--target` (no shared crate: their graphs' features differ).
- Dropped: skipping binaries a run does not load (setup cannot tell; stale binaries would run).
- Measured only: incremental release (CARGO_INCREMENTAL=1): 175-187 -> 48-50 s, +5.5 GB release.

## Next step
- Lane b: send the L4 announcement (final report), then the coordinator reviews and lands.

## Blockers/questions
- Owner: incremental release proposal. The dotfiles' `[build] incremental = false` overrides any
  profile's `incremental = true`: only CARGO_INCREMENTAL=1 turns it on.

## Last verification
- vitest jobhost, sandbox-exec, console-sandbox, jobs/runner, hash: 43/43 pass on the new build.
- check-file-size, node --check: pass.
