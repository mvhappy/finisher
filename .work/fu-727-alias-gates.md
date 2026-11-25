# fu-727-alias-gates

## Goal
#727 owner decisions (a) gate window, (b) re-pointing (publish gate + host check), (c) no aliases in bundled plugins. (d) is on fu-727d-alias-calls.

## Status
- Built: `fin-plugin-api` `command_history` (one comparison), registry publish gate (`editor/names.rs`), host plan check (`plan/names.rs`, `PlanRequest.commandSets`), commit check (`command-names.ts` `record`), typed `PLUGIN_COMMAND_REPOINTED` / `PLUGIN_COMMAND_RENAMED`, live-only alias cap, bundled alias check in `check-registry.mjs`, spec text.

## Next step
- Review the diff; not merged (lane lead merges).

## Blockers/questions
- None.

## Last verification
- See the latest commit message.
