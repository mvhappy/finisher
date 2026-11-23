# fu-l2-7h (Gitea #476, #472, #473, #464, #474, #475, #488)

## Goal
7H eval review follow-ups: #476 (four nits), #472 (fake-claude API-error turn, 429 stops the CLI), #473 (a
server crash during agent.session.start passes through the guard's afterSession), #464 (no child sessions),
#474 (fresh sign-in read before each start), #475 (clean stops a killed run's server on every OS), #488
(packages/eval tests portable to Windows).

## Status
- Implemented test-first: 5fde57dae (#473), b708de6ea (#476), faa57974b (#472), 40eff1e78 (#464),
  0369085d4 (#474), 8ee86c301 (#475), d1dcce292 (#488).

## Next step
- Codex review (codex_o, after its limit resets), merge integration (#402's drive.ts edits may land first), rerun
  targeted checks, land with `merge: fu-l2-7h (#476, #472, #473, #464, #474, #475, #488) into sp4c-edit-breadth`.
- A Windows run of packages/eval: guard-run, server, resume, drive fin_build_variant_recorded; the deep
  check_deep_run_data_removed case (DB_ERROR, likely MAX_PATH); the wrapper-less api_key_vars_scrubbed path.

## Blockers/questions
- runner.rs in fin-agent-fakes is at 596 of 600 lines: the next change there splits it.
- run.ts and check.ts still refuse only `--`-prefixed option values (cli.ts now refuses any `-`).
- drive.ts is at 584 of 600 lines; #402 adds to it too.

## Last verification
- 2026-11-23: vitest eval guard-run/drive/server/resume/drive-start/server-start/tag/preflight-cleanup/cli/
  claude-code/check, finisherd agent-claude-account/agent-rpc, contracts agent/index: all pass; tsc finisherd and
  eval ok; gates 52/52.
