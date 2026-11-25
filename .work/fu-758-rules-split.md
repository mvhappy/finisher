# fu-758-rules-split (#758)

## Goal
Split `apps/finisherd/src/agent/rules.ts` (600 lines) and fix the #747 remembered-lift record:
one node per agent call (not again for a plugin command's host commit), none for a dry run,
failures logged.

## Status
- Built: `command-rules.ts` holds the stage-5 policy (`commandRules`, `ruleDenied`, `where`
  resolution); `rules.ts` keeps `RuleSet`/`LayeredRules` (434 lines). Record fixes and tests in
  `agent-plugin-aliases.test.ts`. Review fixes: a host commit lifted on its plugin command and
  another name records the other (`runOf`, decided again without the run's group); a publish
  failure after the append is logged apart (`runtime-engine.ts` `approvalLifted`). Ready for re-review.

## Next step
- Review, then merge into `sp4c-edit-breadth`.

## Blockers/questions
- none

## Last verification
- vitest agent-rules, -rules-args, -rules-gc, -rules-localize, -approvals, -plugin-aliases,
  -remember-lift, -grants, -lift-cost, agent-runtime, template-gate-server, template-check: 247 passed; tsc clean; `pnpm gates`: all passed.
