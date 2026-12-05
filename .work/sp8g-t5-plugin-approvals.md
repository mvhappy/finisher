# sp8g-t5-plugin-approvals (8G Task 5, #1220)

## Goal
Approvals of kind `plugin` (plan 8G Decision 5, OD3): server-written subject with cost, quota-counted, `remember: false` from the opener, grants one-time and exact by kind, estimate in the hash. 8L Task 10 (#943) uses `askPlugin` / `Approvals.ask(s, "plugin", …)`.

## Status
- Done: refactor split, plugin kind, console cost sentence, D53 predicate fix, spec §7.3 as built. The plan's 9 tests and the regression set pass.

## Next step
- Confirm refactor commit d1ef1d2f2 green alone (scratch worktree run); then `pnpm regen` no diff, `gates.mjs --fast`; push. L2 reviews and lands.

## Blockers/questions
None.

## Last verification
vitest 18 files / 445 tests passed (approvals-plugin + approval, budget, provider, rules regression set); tsc 0; check-file-size 0; check-test-waits 0; cargo fmt --check 0; check-principal-kind 0.
