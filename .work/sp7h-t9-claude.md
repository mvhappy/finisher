# sp7h-t9-claude: 7H Task 9 (Claude Code runner)

## Goal
Plan 7H Task 9 plus #403: `--cli claude` on fake-claude tests; the eval server's own CLI switch check.

## Status
- Done: harness, run.ts wiring (--model, --claude-path), server.ts checkCliSwitches, tests
- Open for the coordinator: a refused agent.session.start (PROVIDER_ACCOUNT_CHANGED, noAccount, MODEL_UNKNOWN) throws out of drive instead of scoring infra (Task 10 needs it)
- Open: the 429 PROVIDER_RATE_LIMITED path is not driven through fake-claude (map.ts unit tests and guard-run cover it)

## Next step
Coordinator: review and merge into sp7h-c.

## Blockers/questions
- none

## Last verification
- vitest packages/eval/src 159/159; pnpm e2e pass; tsc -p packages/eval clean; check-file-size clean
