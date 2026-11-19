# sp7g-c8-guide

## Goal
Plan 7G Task 8 (tracker: Gitea #167): `fin guide [<topic>]`, `agent.guide`, the 20 skill topics,
and the role prompt listing each role's topics (slug + summary), never their texts (OD7, OD9).

## Status
- Topics written and reviewed (`apps/finisherd/src/agent/skills/`).
- Built on Task 1 + integration: `guide.ts`, `session-environment.ts`, `commands/guide.rs`,
  contracts `agent-guide.ts`, scopes, registry rows, `CLI_COMMANDS`/`RPC_METHODS`, tests.
- Full set: not run yet.

## Next step
- Regenerate `registry.json`, run the full set, commit `feat(agent): fin guide and the roles' skill topics`.

## Blockers/questions
- none

## Mutants (killed by)
- topic body appended to the prompt: pending
- a role's topic missing from its list: pending

## Last verification
- `tsc -p apps/finisherd` clean.
