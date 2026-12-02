# sp8l-t4-file-kind (#937, 8L Task 4)

Goal: the `plugin.file` cold kind and input staging (plan 8L Task 4), test-first; stacked on sp8l-t3-sdk-file-commands.
Status: four review rounds fixed; first queue entry cancelled (fin-errors job_codes: three codes lacked job/asset/fix), fixed and resubmitted (--skip-check).
Next step: land wait; then 8L Task 6 (export) after Task 5.
Blockers/questions: none.
Last verification: file_stage, fin-probe, fin-shm, clippy, fin-node build:test, finisherd vitest 193/193, plugin-file-kind 20/20, tsc, gates 63/63 on integration merged. Windows-only paths compiled (clippy x86_64-pc-windows-gnu), never run. After the fin-errors fix, on integration merged: regen, cargo test -p fin-errors, fmt, clippy, gates 65/65.
