# arch-309-subject-contracts

Goal: Task 1 of docs/superpowers/plans/2026-11-23-arch-subject.md (#309, arch D53): optional
`subject` on the principal, `principal-is.ts` predicates, `RpcRule.only: RuleWho` on the 18 rows,
`mayCall`, the chain reading `only` through `RULE_WHO`.

Status: implemented and committed; stacked on arch-242-person-present (Task 5a).

Next step: Batch A Codex review with Tasks 2, 3, 5a; merge in order 1, 2, 3, 5a.

Blockers/questions:
- `isProved` is in `principal-is.ts`; `apps/finisherd/src/principal.ts` keeps its copy until Task 3 moves the callers (principal.ts is Task 2's).

Last verification: vitest packages/contracts + chain + agent-reach 161/161; tsc contracts and finisherd clean; scripts/gates.mjs all 50 passed (2026-11-24).
