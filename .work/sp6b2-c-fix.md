# sp6b2-c-fix (6B-2 Batch C: Tasks 9 and 10)

## Goal
Task 9 (libvpx VP9 decode on Linux), Task 10 (Linux probe rows, codecPlugin guidance); plan
`docs/superpowers/plans/2026-11-17-sub-project-6b2-stateless-platform-codecs.md`.

## Status
- Tasks 9, 10 and the Batch C review fixes (S1-S3, O1-O4) committed; aarch64 gated off (#376).
- The VP9 vectors question is settled on sp6b2 (5cb0fd983, owner decision 2026-11-19).

## Next step
- After sp6b2 lands: merge integration, verify (x86_64 Linux), review, land.
- Spec as built (Task 19) to record the aarch64 gate and the Vp9PluginLinux guidance row.

## Blockers/questions
- None.

## Last verification
- None recorded for the review fixes yet.
