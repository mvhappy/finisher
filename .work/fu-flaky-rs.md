# fu-flaky-rs

## Goal
Deterministic host_common deadlines (#1015); #999, #1000, #1001 fixed here.

## Status
- Land-check hang fixed: the hung-limit tests wait for the reader's wait mark
  (`until_reader_waits`) before moving the test clock.

## Next step
Land with --task 999 1000 1001 1015 (submitted to the land queue).

## Blockers/questions
None.

## Last verification
- Linux, merged with sp4c-edit-breadth: full `node scripts/gates.mjs` all 65 passed; clippy
  -D warnings (fin-jobhost, fin-workers, all features) and fmt clean; fin-jobhost, fin-workers,
  fin-jobs, fin-library tests 845 passed, 0 failed.
- Race reproduced with a temporary 300 ms delay before the reader's mark: both tests hit the
  120 s backstop without the helper and pass with it.
- `host_common -- promote hung_limit`: 30/30 plain, 30/30 beside 8 CPU burners.
- macOS at 1f5a37b36, 8 looping test binaries beside: worker_runtime, walk_fds, host_common 10/10.
