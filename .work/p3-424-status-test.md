# p3-424-status-test

## Goal
#424 follow-up: sandbox-status.test.ts assumed an empty READY; the Linux worker row fails it.

## Status
- The test follows READY per OS.

## Next step
- Review; land.

## Blockers/questions
- None.

## Last verification
- Linux: the old test fails at u.worker on integration; the fixed one passes (11).
