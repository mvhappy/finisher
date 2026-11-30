# fu-flaky-rs

## Goal
Deterministic host_common deadlines (#1015); #999, #1000, #1001 done here (Mac 10/10 each).

## Status
- #1015 fix committed but NOT compiled: worker1 fell under 25 GB free before its build ran.
- `TestQosParams.waitMs` is now optional: generated core types not regenerated yet.

## Next step
On a host with disk: `pnpm regen` (commit the generated core-types change), build, clippy
`-D warnings` on fin-jobhost, fin-jobs, fin-workers (test-hooks), then 10 loaded runs of the
whole `host_common` binary.

## Blockers/questions
worker1 disk (19 GB free); no build there until it is over 25 GB.

## Last verification
eac1f6ba0: Mac 10/10 for #999, #1000, #1001's tests; host_common binary 9/10 (#1015).
