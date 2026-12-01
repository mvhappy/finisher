# sp8l-t4-file-kind (#937, 8L Task 4)

Goal: the `plugin.file` cold kind and input staging (plan 8L Task 4), test-first; stacked on sp8l-t3-sdk-file-commands.
Status: implemented and verified; awaiting review.
Next step: review; then 8L Task 5 (import commit) plugs into `fileKind`'s `directions`.
Blockers/questions: none.
Last verification: cargo test -p fin-node --test file_stage 7/7; clippy -p fin-node -p fin-probe clean; finisherd tsc clean; plugin-file-kind 11/11; existing calls/cold/analysis/commands/host-family tests 141/141; fin-node export pins 3/3; gates 62/62.
