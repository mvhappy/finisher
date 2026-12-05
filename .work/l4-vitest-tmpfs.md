# l4-vitest-tmpfs

Goal: the vitest gate step (scripts/land-vitest.mjs) gives its tests a per-run TMPDIR on /dev/shm when it is a writable, exec tmpfs with >=2 GiB free, removed when vitest ends; else the disk, with a warning like land-rust-tests' tmpfsWarning. Owner approved, with a before/after number on finisherd test files.
Status: implemented; review (gemini-4-neon xhigh) blockers fixed (Windows skips, fake's unset-TMPDIR guard, no host names here), plus noexec/size/spawn-throw handling.
Next step: before/after number (measurement child on a build host); submit; report to orch.
Then (d), only if the number supports it: VITEST_MAX_WORKERS 2 -> 4 in the slow-disk host's presubmit check.env (owner approved conditionally).
Lane open items: fin-store disk-vs-tmpfs measurement child running; send its number to orch. #1112 regression test never run without the fix (no slot).
Blockers/questions: none.
Last verification: node --test land-tmpfs, land-check-rerun, land-rust-tests, land-nextest, land-rust-tests-examples; gates --fast.
