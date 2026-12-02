# sp8j-t9-pack-roles — 8J Task 9, roles consumable from packs (#883)

## Goal
Roles from packs by qualified id; §4.4 steps 5 and 6 for roles; the `role` layer by the
session's recorded id; `kind:roles` in HOST_FEATURES; `packRole` in fin-node.

## Status
- Pack content seam `agent/definitions/pack-content.ts` (in-memory; `// T8:` marks the manifest-backed one).
- `definitions/{names,roles}.ts`; planner, rule layers, subagents, environment and guide read the catalogue.
- Base fixes: Task 7 dropped `UnknownWhereLog` and left its definitions unformatted (fixed here).

## Next step
- Run the verification (below) once the native test build is in.

## Blockers/questions
- Lands after #877, #878, #881 and #882; rebase onto each as it merges.
- T8 (#882): the manifest-backed `PackContent` replaces `MemoryPackContent` in wiring.

## Last verification
- finisherd typecheck clean; tests not yet run (native build queued).
