# sp8g-t5-plugin-approvals (8G Task 5, #1220)

## Goal
Approvals of kind `plugin` (plan 8G Decision 5, OD3): server-written subject with cost, quota-counted, never rememberable (`remember: false` by type, OD3 (a)), grants one-time and exact by kind, estimate in the hash. 8L Task 10 (#943) and 8G Task 14 call `askPlugin(deps, principal, origin, card, idem)`; `Approvals.ask(s, "plugin", …)` takes only a subject and hash `pluginCardOf` wrote together.

## Status
- Done; review 1 items 1-10 fixed (6dd17b8ad); re-check blocker (`fin`/`local` a person by subject + cleared origin, L2 decision) and optional items 1-5 fixed. Squash rejected by L2.

## Next step
- Land: `land submit --lane l2 --task 1220` (full presubmit).

## Blockers/questions
None.

## Last verification
After merging sp4c-edit-breadth (709d24a11) and repointing two imports: tsc 0; check-i18n 0; gates --fast 39 passed; vitest approvals-plugin, agent-approvals, -grants, -console, -remember-scopes, -budget-card, -permissions, -builtin-rules: 8 files, 216 tests passed; pnpm regen 0, no diff.
