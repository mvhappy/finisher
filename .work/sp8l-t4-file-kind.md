# sp8l-t4-file-kind (#937, 8L Task 4)

Goal: the `plugin.file` cold kind and input staging (plan 8L Task 4), test-first; stacked on sp8l-t3-sdk-file-commands.
Status: review rounds fixed; job_codes fix in; #877 (egress SITES) merged and plugin.file classified (agreed with p5); resubmitted (--skip-check).
Next step: land wait; then 8L Task 6 (export) after Task 5.
Blockers/questions: none.
Last verification: on integration with #877 merged: regen clean; cargo test fin-errors, fin-probe, fin-shm, fin-node file_stage; fmt; clippy; fin-node build:test; vitest 82 files 1084 pass, 2 fail (#1027, #1053 pre-existing); tsc; gates 66/66. Windows-only paths compiled only.
