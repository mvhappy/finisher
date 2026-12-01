# sp8l-t4-file-kind (#937, 8L Task 4)

Goal: the `plugin.file` cold kind and input staging (plan 8L Task 4), test-first; stacked on sp8l-t3-sdk-file-commands.
Status: implemented; review 1 (7 blockers + 2 optional) fixed and verified; awaiting re-review.
Next step: re-review; then 8L Task 5 plugs into `fileKind`'s `directions` (rerun: idempotent by job id).
Blockers/questions: none.
Last verification: file_stage 10/10 (3 new fail without fixes); fin-probe 147/147; clippy fin-node+fin-probe clean; finisherd tsc clean; plugin-file-kind 17/17 (6 new each fail with its fix reverted); calls/cold/analysis/commands/host-family/svg-check set 190/190; gates 62/62.
