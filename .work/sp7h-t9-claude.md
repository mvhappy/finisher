# sp7h-t9-claude: 7H Task 9 (Claude Code runner)

## Goal
Plan 7H Task 9 plus #403: `--cli claude` on fake-claude tests; the eval server's own CLI switch check.

## Status
- Harness, run.ts wiring (--model, --claude-path), server.ts checkCliSwitches, tests written
- Tests not yet run: the build (fin, fin-eval, fake-claude, fin-node test-hooks) waits on the heavy lock

## Next step
Build under the lock; vitest packages/eval/src; pnpm e2e; fix; report to sp7h-c's coordinator.

## Blockers/questions
- none

## Last verification
- tsc -p packages/eval: clean
