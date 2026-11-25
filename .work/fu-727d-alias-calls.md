# fu-727d-alias-calls

## Goal
#727 owner decision (d): a plugin command runs by a live alias with the host's `deprecated` notice; a retired alias answers `COMMAND_RETIRED`; cards show the current name plus the spelling used. Stacked on fu-727-alias-gates (b's host rule).

## Status
- Built: `commands.ts` resolve (live alias → `called`, retired → `COMMAND_RETIRED`), `command-run.ts` notice, `PluginCommandInfo.aliases` + `PluginCommandRunResult.deprecated`, fin's `info_of`, `Subject.spelling`, spec text.

## Next step
- Merge after fu-727-alias-gates.

## Blockers/questions
- The journal's `plugin.command` entry names the current command only (no spelling field in its v1 schema).

## Last verification
- 2026-11-25: vitest plugins-command-alias-run, agent-plugin-aliases, plugins-commands, agent-approvals ok; cargo test fin plugin_cmd, fin-plugin-api protocol ok; tsc ok.
