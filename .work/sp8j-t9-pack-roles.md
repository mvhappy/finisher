# sp8j-t9-pack-roles — 8J Task 9, roles consumable from packs (#883)

## Goal
Roles from packs by qualified id; §4.4 steps 5 and 6 for roles; the `role` layer by the
session's recorded id; `kind:roles` in HOST_FEATURES; `packRole` in fin-node.

## Status
- Pack content seam `agent/definitions/pack-content.ts`: identical to Task 10's (sp8j-t10-pack-prompts).
- `definitions/{names,roles}.ts`; planner, rule layers, subagents, environment and guide read the catalogue.
- Base fix: Task 7 dropped `UnknownWhereLog` (same as a75c94161); fmt of Task 7 files is lane L2's.

## Next step
- UNVERIFIED: build fin-node test binary, see the 10 tests in test/agent-roles-packs.test.ts pass
  (and fail with the impl stashed), run role/session-start/rule-layer tests, Rust tests, regen, gates.

## Blockers/questions
- Lands after #877, #878, #881 and #882; rebase onto each as it merges.
- T8 (#882): the manifest-backed `PackContent` replaces `NO_PACK_CONTENT` in wiring.
- On merge with Task 10: wire `prompts.ts` `PromptRoleOf` to `RoleCatalogue.promptRoleOf`.

## Last verification
- finisherd typecheck clean, check-private-door clean. No test run: heavy lock busy for 30 min (unverified).
