# sp7g-f21-plan-reach (Gitea #21)

## Goal
A plan session's plugin rights reach its base branch read-only (owner decision 2026-11-18):
PreCommand guards receive its calls; read-only plugin.command.run works; writes stay refused.

## Status
- Fix: rights.ts `sessionReach` + `rightsFor` (branch {root: base, subtree: false}, no project.write),
  reach.ts `agentSubtree` plan path -> agent/reach.ts `BranchReach.isBase`; hooks.ts, handlers.ts use it.
- Tests: plugins-rights (plan_session_reach_is_read_only, only-plan-base), plugins-hooks
  (plan_session_calls_reach_guards), plugins-commands-server (plan_session_runs_read_plugin_command,
  plan_session_write_plugin_command_refused).
- Write refusal from plan: PLUGIN_PERMISSION_DENIED {perm: project:write, missing: invoker}, before any job.

## Next step
- Spec 7 §6.1 bullet HELD: spec 7 overlaps home/arch-330, arch-332, arch-362 (owner overlap rule).
  Text to add after the OD6 bullet once they land:
  "**Decided (owner, 2026-11-18; Gitea #21):** a `plan` session's plugin rights reach its base
  branch read-only (`branch: {root: base, subtree: false}`, never `project.write`): plugin
  `PreCommand` guards receive its calls and read-only `plugin.command.run` works; a writing
  command is refused before it runs (`PLUGIN_PERMISSION_DENIED {perm: project:write, missing: invoker}`)."

## Blockers/questions
- Spec 7 edit waits on the coordinator (overlap above). Spec 8 §8 already records the decision.

## Last verification
- pending
