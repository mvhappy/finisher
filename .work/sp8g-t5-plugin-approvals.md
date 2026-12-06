# sp8g-t5-plugin-approvals (8G Task 5, #1220)

## Goal
Approvals of kind `plugin` (plan 8G Decision 5, OD3): server-written subject with cost, quota-counted, never rememberable (`remember: false` by type, OD3 (a)), grants one-time and exact by kind, estimate in the hash. 8L Task 10 (#943) and 8G Task 14 call `askPlugin(deps, principal, origin, card, idem)`; `Approvals.ask(s, "plugin", …)` takes only a subject and hash `pluginCardOf` wrote together.

## Status
- Done, and the Opus review's items 1-10 fixed (origin check, volatile args, remember typed false, ceiling wording, approve question, token entries, plain-JSON args, validation order, Runtime.approve journal, spec). Item 11 (squash) rejected by L2.

## Next step
- L2 reviews and lands.

## Blockers/questions
None.

## Last verification
vitest approvals-plugin 11/11 + 17 regression files (447 tests, one test bug fixed since, then the file alone 11/11); tsc 0; pnpm regen 0, no diff; gates --fast 36 passed; check-file-size, check-test-waits, check-principal-kind, cargo fmt --check 0.
