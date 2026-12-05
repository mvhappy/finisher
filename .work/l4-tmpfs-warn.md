# l4-tmpfs-warn

Goal: the land check's Rust test step says so in its log when /dev/shm is short of the tmpfs runner's 512 MiB floor (its tests then fsync on disk, several times slower). Proposal item (3) of the build-host IO diagnosis.
Status: land-rust-tests.mjs tmpfsWarning + test; land tests 55/55 + 5/5, fast gates 36/36.
Next step: hold until orch relays the owner's OK; then Opus review, submit.
Blockers/questions: owner's OK (via orch).
Last verification: node --test land-rust-tests, land-nextest, land-check-rerun, land-rust-tests-examples; gates --fast.
