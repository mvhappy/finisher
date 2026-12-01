# sp8l-t4-file-kind (#937, 8L Task 4)

Goal: the `plugin.file` cold kind and input staging (plan 8L Task 4), test-first; stacked on sp8l-t3-sdk-file-commands.
Status: implemented; reviews 1-4 fixed and verified (round 4: input-only DELETE create, checked discard + leftover fallback, narrowed leaf contract); awaiting review.
Next step: re-review; then 8L Task 5 plugs into `fileKind`'s `directions` (rerun: idempotent by job id).
Blockers/questions: none.
Last verification: file_stage 12/12; fin-probe 148/148 (leaf test fails on the round-3 tree.rs); fin-shm 68/68; clippy -D warnings Linux (fin-node, fin-probe, fin-shm) and x86_64-pc-windows-gnu (fin-shm, fin-probe) clean; fmt clean; tsc clean; plugin-file-kind 20/20; gates 62/62. Windows runtime not run.
