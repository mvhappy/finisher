# l4-vitest-tmpfs

Goal: the vitest gate step (scripts/land-vitest.mjs) gives its tests a per-run TMPDIR on /dev/shm when it is a writable tmpfs with >=2 GiB free, removed on exit; else the disk, with the same warning as land-rust-tests' tmpfsWarning. Owner approved (orch, 12-05 ~10:00 CET), with a before/after number on one finisherd test file.
Status: implemented (land-tmpfs.mjs shared probe; land-vitest gives vitest a per-run /dev/shm TMPDIR, >=2 GiB, removed at end); land tests 65/65, gates --fast 36/36. Measuring before/after on pc-worker.
Next step: before/after number (child on pc-worker); gemini-4-neon xhigh review; submit; report to orch.
Then (d), only if the number supports it: VITEST_MAX_WORKERS 2 -> 4 in the t3code presubmit check.env (owner approved conditionally).
Lane open items: fin-store disk-vs-tmpfs measurement child running on pc-worker (thread mcp:launch:b6f1501c…, task "L4 fin-store tmpfs measure pc-worker"); send its number to orch. #1112 regression test never run without the fix (no slot).
Blockers/questions: none.
Last verification: node --test land-tmpfs, land-check-rerun, land-rust-tests, land-nextest, land-rust-tests-examples (65/65); gates --fast 36/36.
