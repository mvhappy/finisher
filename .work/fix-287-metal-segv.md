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

Next step: ~10 cold Metal cache rounds (lane a approved). The cache
`$(getconf DARWIN_USER_CACHE_DIR)/com.apple.metal` is moved to the sibling
`com.apple.metal.fin287-saved` during them; if that sibling exists, move it back over any
run-created `com.apple.metal`. No repro: review + land the tooling without --task.

Blockers/questions: none.

Last verification: forced SIGSEGV (kill -SEGV) on a release test-hooks worker printed a
symbolised backtrace; cargo build of the release test binaries succeeded.
