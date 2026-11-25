# fu-690-seen-residuals

Goal: #690's remaining items: history dry-run cursor check, main.ts headroom, a person's blind snap.rev test.

Status:
- cli_history dry run compares raw fin-config.json around each dry run: written, run pending.
- main.ts split (agent/listener-serve.ts, run-serve.ts): typechecks.
- plugins-commands-seen blind-rev vitest: written, run pending.

Next step: run cli_history, the finisherd vitest and gates; fix what fails.

Blockers/questions:
- #690 keeps two open comments: the person cursor shared across $FIN_AUTHOR (design choice) and the rewind race between fin's snapshot and the host's pin (needs a seenGeneration in plugin.command.run).

Last verification: pnpm --filter finisherd typecheck passes.
