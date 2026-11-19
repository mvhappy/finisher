# sp7g-c8-guide

## Goal
Plan 7G Task 8 (tracker: Gitea #167): `fin guide [<topic>]`, `agent.guide`, the 20 skill topics,
and the role prompt listing each role's topics (slug + summary), never their texts (OD7, OD9).

## Status
- Topics written and reviewed (`apps/finisherd/src/agent/skills/`).
- Built on Task 1 + integration: `guide.ts`, `session-environment.ts`, `commands/guide.rs`,
  contracts `agent-guide.ts`, scopes, registry rows, `CLI_COMMANDS`/`RPC_METHODS`, tests.
- Feature committed; targeted tests green (agent-guide 10/10, fin bin + cli_guide/agent/7g_flags).
- Full set: in progress.

## Next step
- Run the owner's full set; record results here.

## Blockers/questions
- none

## Mutants (killed by)
- topic body appended to the prompt (`topicBlock` + texts): killed by `role_prompt_lists_topics_not_texts`
- a role's topic missing from its list (`topicsOf(...).slice(1)`): killed by `role_prompt_lists_topics_not_texts`

## Last verification
- `tsc -p apps/finisherd` clean; `cargo fmt --all --check` clean; check-registry --write regenerated.
