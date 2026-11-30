# fu-flaky-rs

## Goal
Make the Rust flakes #982, #999, #1000, #1001 deterministic (no retries, longer timeouts or
looser assertions) and prove each with 10 loaded runs; stress-prove #1002's fix from
fu-228-ci-reds-2 without changing it here.

## Status
- #999: alive test waits for six `alive`s while the job holds the run loop (no 500 ms window).
- #1000: walker deadlines on an injectable `WalkClock`; the test drives it.
- #1001: `HostOptions::stall_clock_for_test`; the test moves it per progress.
- #982: not reproduced yet.

## Next step
Build, red runs on the old tests, then 10 loaded runs each; reproduce #982.

## Blockers/questions
None.

## Last verification
None yet.
