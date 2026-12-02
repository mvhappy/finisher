# sp8j-t9-pack-roles — 8J Task 9, roles consumable from packs (#883)

## Goal
Roles from packs by qualified id; §4.4 steps 5 and 6 for roles; the `role` layer by the
session's recorded id; `kind:roles` in HOST_FEATURES; `packRole` in fin-node.

## Status
- Implemented and verified on macOS; base `p8j-t7-role-schemas` (4e14c73f4) merged in.
- Review fixed: an agent's spawn refusal lists only targets that resolve for it (fc §2.3).
- Pack content seam `agent/definitions/pack-content.ts`: identical to Task 10's (sp8j-t10-pack-prompts).
- `kind:roles` is a post-freeze kind: no legacy row; its handbook row comes from `RoleDefinition`.

## Next step
- Blocker 2 (manifest-backed `PackContent` at startup) waits for Task 8 (#882); then re-review and land.

## Blockers/questions
- Lands after #877, #878, #881 and #882; rebase onto each as it merges.
- T8 (#882): the manifest-backed `PackContent` replaces `NO_PACK_CONTENT` in wiring.
- On merge with Task 10: wire `prompts.ts` `PromptRoleOf` to `RoleCatalogue.promptRoleOf`.

## Last verification
- macOS: agent-roles-packs 10/10 (9/10 fail on base with the new modules unwired); agent rpc,
  tools, roles, session, rules, saved-prompts, critic, subagents, guide: 357 pass, 3 skipped.
- cargo test -p fin-plugin-api and -p fin-node pass; finisherd typecheck, regen clean, gates 62/62.
