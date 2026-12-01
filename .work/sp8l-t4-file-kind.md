# sp8l-t4-file-kind (#937, 8L Task 4)

Goal: the `plugin.file` cold kind and input staging (plan 8L Task 4), test-first; stacked on sp8l-t3-sdk-file-commands.
Status: implemented; review 1 and re-review (3 blockers + 2 optional) fixed and verified; awaiting review.
Next step: re-review; then 8L Task 5 plugs into `fileKind`'s `directions` (rerun: idempotent by job id).
Blockers/questions: none.
Last verification: file_stage 11/11; fin-probe 148/148; clippy fin-node+fin-probe clean; fmt clean; finisherd tsc clean; plugin-file-kind 20/20; existing set 192/193 then pause test fixed (20/20); each new test fails with its fix undone; gates 62/62.
