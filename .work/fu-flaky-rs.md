# fu-flaky-rs

## Goal
Deterministic host_common deadlines (#1015); #999, #1000, #1001 fixed here.

## Status
- Review fixes built and verified; 10-run loaded proofs green on the macOS host.

## Next step
Land with --task 999 1000 1001 1015.

## Blockers/questions
None.

## Last verification
- Linux: check-generated-types ok; clippy -D warnings and fmt clean on fin-jobs, fin-jobhost,
  fin-workers (test-hooks), fin-library; touched test binaries green.
- macOS at 1f5a37b36, 8 looping test binaries beside, ~0% idle CPU: worker_runtime 10/10,
  walk_fds 10/10, host_common 10/10.
