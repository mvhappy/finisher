# sp7g-f21-plan-reach (Gitea #21)

## Goal
A plan session's plugin rights reach its base branch read-only (owner decision 2026-11-18):
PreCommand guards receive its calls; read-only plugin.command.run works; writes stay refused.

## Status
- Fix in: rights.ts `sessionReach` + `rightsFor` (branch {root: base, subtree: false}, no project.write),
  reach.ts `agentSubtree` plan path -> agent/reach.ts `BranchReach.isBase`; hooks.ts, command-rpc.ts use it
  (command-rpc takes `sessionOf`, so handlers.ts stays at 596 lines, under hooks-chain's 597 budget).
- Tests: plugins-rights, plugins-hooks plan_session_calls_reach_guards, plugins-commands-server (2 plan cases).
- Spec 7 §6.1 #21 bullet added (arch-330/332/362 landed on integration).

## Next step
- Run plugins-hooks plan_session_calls_reach_guards on the old src (base versions of the 8 src files in
  `git diff --stat home/sp4c-edit-breadth...HEAD`) to show it fails, then on the fix.
- Run with the fix: plugins-* (all), agent-reach, agent-keys-reach, agent-session-roots, agent-jobs-modes,
  agent-attribution, agent-cowriter, agent-cowriter-review, agent-review, agent-review-link, agent-rollback,
  agent-sandbox-seams, credentials, hooks-chain.

## Blockers/questions
- Heavy lock 1 was held by other agents for 2 h+ (load ~80, swap full); no vitest run got it on 2026-11-23.

## Last verification
- 2026-11-23: fin-node build + build:test ok; tsc --noEmit -p apps/finisherd ok; check-file-size ok.
- 2026-11-21: vitest plugins-rights 11/11, plugins-commands-server 5/5; both failed first on old src.
