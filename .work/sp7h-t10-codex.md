# sp7h-t10-codex — 7H Task 10: Codex runner (#828, lane l2)

## Goal
`packages/eval/src/harness/codex.ts` (+ test on `fake-codex`): `--cli codex:<model>`, ChatGPT
sign-in only, token budget as the per-session limit; plan tests codex_variant_runs,
api_key_sign_in_refused, account_change_is_infra, plan_limit_stops_cli.

## Status
- Harness, run.ts/server.ts/guard.ts seams and tests written; 7 of 11 codex tests pass.
- Judge ruling recorded in the plan's Task 10 As-built notes (model must be named).

## Next step
- After 7E Task 13 lands (Codex `costBasis: subscription`): merge integration, rerun
  `harness/codex.test.ts`; then cli/guard tests, typecheck, regen, gates, Opus review, land.

## Blockers/questions
- 7E Task 13 not built: Codex usage has no costBasis -> `unknown` -> guard stops the run after
  session 1 (codex_variant_runs, mid-run apiKey, account_change_is_infra fail on it).

## Last verification
- vitest harness/codex.test.ts: 4 failed / 7 passed (3 on the blocker, 1 test fixed since).
- vitest cli.test.ts: pass. tsc packages/eval: pass.
