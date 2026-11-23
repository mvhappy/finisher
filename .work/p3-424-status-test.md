# p3-424-status-test

## Goal
#424 follow-up: sandbox-status.test.ts assumed an empty READY; the Linux worker row fails it.

## Status
- The test follows READY per OS. Reviewed by Fable (Codex at its usage limit): no blockers;
  both optional points applied.

## Next step
- Land.

## Blockers/questions
- None.

## Last verification
- Linux: the old test fails at u.worker on integration; the fixed one passes (11), also with
  FIN_TEST_SANDBOX_READY=agent; typecheck clean; gates 48/50 (typecheck fixed since;
  clippy-config fails on integration, #549).
