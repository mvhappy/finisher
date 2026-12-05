# sp8g-t5-plugin-approvals (8G Task 5, #1220)

## Goal
Approvals of kind `plugin` (plan 8G Decision 5, OD3): `Approvals.ask` accepts `plugin`; server-written subject with cost; counted by quotas; `remember: false` from the opener; grants one-time and exact by kind; the estimate in the hash. 8L Task 10 (#943) uses `Approvals.ask(s, "plugin", …)` / `askPlugin` with `remember: false`.

## Status
- Commit 1 (refactor, behaviour unchanged): `agent/approvals.ts` -> `agent/approvals/{index,ask,cards,remember}.ts`; importers updated. tsc clean. Regression vitest NOT yet run.
- Commit 2 (feat, code written, tests NOT yet run): `ASKED_KINDS` += plugin; `Grants.consume/restore` by kind (`GrantKind`); `pluginCardOf` + `moneyText` + `isPluginSubject` (cards.ts); `approvals/plugin.ts` `askPlugin` (person / granted / APPROVAL_PENDING / APPROVAL_REQUIRED, auth.denied audit rows); `ApprovalCost` in contracts `agent-records.ts`; remember-scopes `REMEMBERED_KINDS`, plugin `notRememberable` text; answer admits plugin kind.
- Tests written: `apps/finisherd/test/approvals-plugin.test.ts` (all 9 plan tests). Never run (the fail-first run was not done: the host's heavy lock was held; then the account move stopped work).

## Next step
1. `CARGO_TARGET_DIR=<per-worktree dir> node scripts/dev/target-handoff.mjs`, then `heavy bash -c 'npx vitest run apps/finisherd/test/approvals-plugin.test.ts'` plus the regression set: agent-approvals, agent-remember-scopes, agent-grants, agent-budget-card, agent-process-approval, agent-remember-lift, agent-portable-remember, agent-permissions, agent-builtin-rules, agent-rules-plugin-egress{,-paths,-tick}, agent-codex-budget, agent-claude-budget, budgets, customise-rpc.
2. Fix failures; check the refactor commit is green on its own (`git stash`-free: check out d1ef1d2f2 in a scratch worktree if needed).
3. Spec: agent §7.3 "As built (7B)" line 517 says "`plugin` is not opened by anything yet": amend to point at `approvals/plugin.ts`.
4. Console card text (`agent/console.ts` approve prompt): show `subject.cost` for plugin cards (plan's file list).
5. Verify: `pnpm regen` no diff; `FIN_GATE_BASE=home/sp4c-edit-breadth node scripts/gates.mjs --fast`; `check-test-waits.mjs`; `check-file-size.mjs`; tsc; `cargo fmt --all --check`.

## Blockers/questions
None. Decisions (record in the feat commit body): plugin cards rememberable only when the opener says `remember: true` (explicit, no default); fail closed for mcp/plugin/sessionless principals (APPROVAL_REQUIRED); persons need no card.

## Last verification
`npx tsc -p apps/finisherd/tsconfig.json --noEmit` exit 0 (both commits). No vitest run yet.
