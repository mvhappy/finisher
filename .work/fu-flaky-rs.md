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
- Linux at the regen commit (the build host): check-generated-types ok; clippy -D warnings and fmt
  clean on fin-jobs, fin-jobhost, fin-workers (test-hooks), fin-library; tests: fin-jobs
  worker_runtime, fin-library walk_fds and lib, fin-jobhost, fin-workers host_common 36/0,
  host_unix, family_test all green. 10-run loaded proofs: on the macOS host next.
