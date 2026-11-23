# p3-424-helper-grants

## Goal
#424: the worker row on Linux: helpers mapped, the finisherd job tests pass with the row on,
full sets with FIN_TEST_SANDBOX_READY=worker, `feat(sandbox): enable worker on linux`.

## Status
- Measured: 24 of 326 job tests fail with the row on (7C plan Task 19, four groups).
- Plan Task 19 written (open points A–D); to design review.

## Next step
- Record decisions; steps 1–4.

## Blockers/questions
- None yet.

## Last verification
- FIN_TEST_SANDBOX_READY=worker,plugin vitest apps/finisherd/test/jobs: 24 failed, 300 passed.
- lavapipe present on this host (lvp_icd.json).
