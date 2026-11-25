# fu-727d-alias-calls

## Goal
#727 owner decision (d): a plugin command runs by a live alias with the host's `deprecated` notice; a retired alias answers `COMMAND_RETIRED`; cards show the current name plus the spelling used. Stacked on fu-727-alias-gates (b's host rule).

## Status
- Built: `commands.ts` resolve (live alias → `called`, retired → `COMMAND_RETIRED`), `command-run.ts` notice, `PluginCommandInfo.aliases` + `PluginCommandRunResult.deprecated`, fin's `info_of`, `Subject.spelling`, spec text.

## Next step
- Polish round done (items 8-10), rebased on fu-727-alias-gates; merge after it.

## Blockers/questions
- Owner: "audit rows" (journal `plugin.command` names the current command only; the approval record carries the spelling).

## Last verification
- 2026-11-25 polish: cargo test -p fin-registry -p fin-plugin-api -p fin-errors 317 ok; fin plugin_cmd 6 ok; vitest agent-plugin-aliases, plugins-command-names, plugins-command-alias-run, plugins-commands, agent-approvals 69 ok; tsc ok; pnpm gates 56/56.
