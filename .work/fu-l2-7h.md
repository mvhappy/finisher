# fu-l2-7h (Gitea #476, #472, #473)

## Goal
7H eval review follow-ups: #476 (four nits), #472 (fake-claude API-error turn, 429 stops the CLI), #473 (a
server crash during agent.session.start passes through the guard's afterSession).

## Status
- Implemented test-first: 5fde57dae (#473), b708de6ea (#476), faa57974b (#472).

## Next step
- Codex review (codex_o, after its limit resets), merge integration (#402's drive.ts edits may land first), rerun
  targeted checks, land with `merge: fu-l2-7h (#476, #472, #473) into sp4c-edit-breadth`.

## Blockers/questions
- runner.rs in fin-agent-fakes is at 596 of 600 lines: the next change there splits it.
- run.ts and check.ts still refuse only `--`-prefixed option values (cli.ts now refuses any `-`).

## Last verification
- 2026-11-23: vitest drive-start/drive/guard 42, claude-code/preflight-cleanup/cli/server-start 25; cargo test and
  clippy -p fin-agent-fakes ok; gates 52/52.
