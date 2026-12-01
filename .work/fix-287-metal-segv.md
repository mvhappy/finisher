# fix-287-metal-segv

Goal: find and fix the macOS (Metal) signal-11 worker deaths under load (#287).

Status: not reproduced. 32 loaded rounds of all 58 fin-workers release test binaries at once
(FIN_REQUIRE_GPU=1, Metal), 0 signal-11 deaths:
- 4 rounds beside 6 busy loops; 10 rounds beside 10 busy loops
- 6 rounds beside 10 busy loops and `memory_pressure -S -l warn` (no real pressure)
- 6 rounds beside a 14 GiB hog (compressed away), 6 beside a 15 GiB random hog (34% free, swap 5.5 GiB)

Tooling on this branch (test-hooks builds only): the worker prints a symbolised backtrace on
SIGSEGV/SIGBUS (`test_family/segv_trace.rs`); `FIN_TEST_WORKER_STDERR_DIR=<dir>` keeps each
worker's stderr in `<dir>/<test pid>-<n>.log` (`tests/support/mod.rs`).

Next step: codex_o review of the tooling, Linux land-check on pc-worker, then
`land submit --lane a` without --task (#287 stays open); post the cold-cache numbers on #287.

Blockers/questions: none.

Last verification: family_test 17/17 (3 runs; the new fatal-signal test failed before the
handler re-raised), clippy -D warnings clean, fmt clean.
