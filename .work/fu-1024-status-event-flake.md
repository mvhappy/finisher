# fu-1024-status-event-flake

## Goal
Fix flaky `apps/finisherd/test/generated-results.test.ts` status-event test (#1024): await the first `status` event instead of `expect.poll`'s 1 s budget.

## Status
- Test fix committed. Unverified: repro + strict loop pending.

## Next step
- Repro: scratch copies with `onEvent` delivering each event 1.5 s late; before fails, after passes, 3x each.
- Run the file 10x with FIN_STRICT_TIMING=1.
- finisherd typecheck; comment cause and fix on #1024 (don't close).

## Blockers/questions
- None.

## Last verification
- None yet (native test build never ran: the host's heavy lock was held by another job).
