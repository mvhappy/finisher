# sp7g-c8-guide

## Goal
Plan 7G Task 8 (tracker: Gitea #167, landing #369): `fin guide [<topic>]`, `agent.guide`, the 20 skill
topics, and the role prompt listing each role's topics (slug + summary), never their texts (OD7, OD9).

## Status
- Feature committed; integration merged (wiring.ts: shell attribution + session environment).
- Codex review: two blockers, fixes committed, not yet run: `agent.guide` takes any topic length
  (GUIDE_TOPIC_UNKNOWN, not a schema refusal); topic examples parsed by clap
  (`src/guide_topics_tests.rs`). Optional: `fin log <txId>` text names the 20-entry cap.

## Next step
- Run the fixes' tests (red on the old code, green now), then the landing full set; land after
  sp7g-b3-batch (registry.json regenerated).

## Blockers/questions
- none

## Mutants (killed by)
- topic body appended to the prompt (`topicBlock` + texts): killed by `role_prompt_lists_topics_not_texts`
- a role's topic missing from its list (`topicsOf(...).slice(1)`): killed by `role_prompt_lists_topics_not_texts`

## Last verification
- Before the review fixes: `tsc -p apps/finisherd` clean; `cargo fmt --all --check` clean;
  agent-guide 10/10, fin bin + cli_guide/agent/7g_flags.
