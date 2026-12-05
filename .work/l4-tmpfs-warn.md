# l4-tmpfs-warn

Goal: the land check's Rust test step says so in its log when the tmpfs runner cannot use /dev/shm (unwritable, or short of its 512 MiB floor), since its tests then fsync on disk, several times slower.
Status: owner approved; Opus review done, findings fixed (writability, no warning when no runner); submitting to the land queue.
Next step: land, then wt-done.
Blockers/questions: none.
Last verification: node --test land-rust-tests, land-nextest, land-check-rerun, land-rust-tests-examples; gates --fast.
