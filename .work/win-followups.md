# win-followups

## Goal
Windows follow-ups #188, #205, #206, #207 and the free #234 rows (4A, 5A, 5B x2, 5C, 5D budget, 5E, 6A), built and run on the Windows PC.

## Status
- #188: escape_windows.rs + probe escape ops + plan 7C Decision 27 written; not yet compiled or run on Windows.
- #205: engine.test event-loop case made strict-only; control_store_budget and dispatch p50 bounds still to check against Windows figures; run procedure doc still to write (README is touched by sp7e2-am0b).
- #206: watcher fix (known directory's own change rescans it) + tests; Windows run owed.
- #207, #234: not started (need the Windows PC).

## Next step
Windows PC online: clone/fetch win-followups, build fin-sandbox tests, run escape_windows non-elevated (Task Scheduler), then watch.test.ts.

## Blockers/questions
- The Windows PC does not answer (no route); likely booted into Linux.

## Last verification
- node --test scripts/sandbox-suite.test.mjs: pass (Linux VM).
