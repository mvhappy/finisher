# sp8l-t4-file-kind (#937, 8L Task 4)

Goal: the `plugin.file` cold kind and input staging (plan 8L Task 4), test-first; stacked on sp8l-t3-sdk-file-commands.
Status: implemented; reviews 1-3 fixed and verified (round 3: confined unlink, Windows discard by handle, gated tests, Decision 3 amended); awaiting review.
Next step: re-review; then 8L Task 5 plugs into `fileKind`'s `directions` (rerun: idempotent by job id).
Blockers/questions: none.
Last verification: file_stage 12/12; fin-probe 148/148; fin-shm 68/68; clippy -D warnings fin-node/fin-probe/fin-shm (linux) and fin-shm/fin-probe (x86_64-pc-windows-gnu) clean; fmt clean; tsc clean; plugin-file-kind 20/20; earlier vitest set 193/193; each new test fails with its fix undone; gates 62/62. Windows runtime untested.
