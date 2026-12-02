# sp8j-t9-pack-roles — 8J Task 9, roles consumable from packs (#883)

## Goal
Roles from packs by qualified id; §4.4 steps 5 and 6 for roles; the `role` layer by the
session's recorded id; `kind:roles` in HOST_FEATURES; `packRole` in fin-node.

## Status
- Implemented and verified on macOS; base `p8j-t7-role-schemas` (58c2ba910) merged in.
- Pack content seam `agent/definitions/pack-content.ts`: identical to Task 10's (sp8j-t10-pack-prompts).
- `kind:roles` is a post-freeze kind: no legacy row; its handbook row comes from `RoleDefinition`.

## Next step
- Review, then land after its dependencies.

## Blockers/questions
- Lands after #877, #878, #881 and #882; rebase onto each as it merges.
- T8 (#882): the manifest-backed `PackContent` replaces `NO_PACK_CONTENT` in wiring.
- On merge with Task 10: wire `prompts.ts` `PromptRoleOf` to `RoleCatalogue.promptRoleOf`.

## Last verification
- macOS: agent-roles-packs 10/10 (9/10 fail on base with the new modules unwired); agent rpc,
  tools, roles, session, rules, saved-prompts, critic, subagents, guide: 357 pass, 3 skipped.
- cargo test -p fin-plugin-api and -p fin-node pass; finisherd typecheck, regen clean, gates 62/62.
