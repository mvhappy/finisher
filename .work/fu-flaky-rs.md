# fu-flaky-rs

## Goal
Deterministic host_common deadlines (#1015); #999, #1000, #1001 fixed here.

## Status
- Review fixes in progress: regen for optional `TestQosParams.waitMs`, #999 overall alive
  deadline, #1000 clock read before stamps, hang backstops, hung scale test on the clock.

## Next step
Build, clippy `-D warnings` (fin-jobs, fin-library, fin-jobhost, fin-workers), one run of the
touched test binaries, `node scripts/check-generated-types.mjs`; then 10 loaded runs of the
whole `host_common` binary on the macOS host.

## Blockers/questions
The build host's disk: no build while under 25 GB free.

## Last verification
eac1f6ba0: macOS host 10/10 for the #999, #1000, #1001 tests; host_common binary 9/10 (#1015).
