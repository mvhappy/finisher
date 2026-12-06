# sp8g-t5-plugin-approvals (8G Task 5, #1220)

## Goal
Approvals of kind `plugin` (plan 8G Decision 5, OD3): server-written subject with cost, quota-counted, never rememberable (`remember: false` by type, OD3 (a)), grants one-time and exact by kind, estimate in the hash. 8L Task 10 (#943) and 8G Task 14 call `askPlugin(deps, principal, origin, card, idem)`; `Approvals.ask(s, "plugin", …)` takes only a subject and hash `pluginCardOf` wrote together.

## Status
- Done; review 1 items 1-10 fixed (6dd17b8ad); re-check blocker (`fin`/`local` a person by subject + cleared origin, L2 decision) and optional items 1-5 fixed. Squash rejected by L2.

## Next step
- L2 reviews and lands.

## Blockers/questions
None.

## Last verification
vitest approvals-plugin + 18 regression files (incl. agent-console): 19 files, 467 tests passed; tsc 0; gates --fast 36 passed; check-file-size, check-test-waits, check-principal-kind, cargo fmt --check 0; pnpm regen re-run pending at commit.
