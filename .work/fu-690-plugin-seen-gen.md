# fu-690-plugin-seen-gen

## Goal
Issue #690, last two items (design ruling 2026-11-25):
1. Text only: the person file cursor stays shared across `$FIN_AUTHOR` (plan Task 7, sp7 §11.2, arch D41).
2. `plugin.command.run` gains optional `seenGeneration`; host passes it to the store; `fin` sends
   the cursor at its own generation; `server.hello` feature `plugin.command.seenGeneration`.

## Status
- Done; review (Opus 5.5) fixes applied: plugin-run seen advice, commit-channel comments, lenient
  cursor generation. home/sp4c-edit-breadth merged in. Awaiting merge.

## Next step
- Review; merge; close #690 citing the merge commit.

## Blockers/questions
- Merge care: fu-571-output-pass also edits command-run.ts, plugin_cmd.rs (+3 lines: 596
  after both), plugin_command.rs, the arch and sp7 specs; arch-321-presence edits the arch spec.

## Last verification
- After merging home/sp4c-edit-breadth: cli_seen_write 17/17, live plugin_command 8/8
  (FIN_REQUIRE_SERVER=1), vitest plugins-commands-seen + plugins-commands 34/34, finisherd
  typecheck clean, clippy -p fin --no-deps -D warnings clean, gates 56/56.
