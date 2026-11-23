# fu-l2-fin

## Goal
Fix #477, #385, #386, #387 and #341 in the `fin` CLI, one commit per issue, onto `sp4c-edit-breadth`.

## Status
- All five issues fixed and committed (test-first); not pushed, not merged, issues still open.

## Next step
- Owner review of two calls: #387 keeps failing closed (`IDEM_KEY_REUSED {compared: false}`) instead of answering the commit; #341 adds `fin project open --id` and no `--json` flag.
- Merge into `sp4c-edit-breadth`, then close #477, #385, #386, #387, #341 citing the merge commit.
- #385 follow-up, left open: whether `argsHash` should cover file content for `caption.import` and `asset.add` (file a new issue if wanted).

## Blockers/questions
- `apps/finisherd/test/agent-saved-prompts.test.ts`: 6 tests fail with `HARNESS_UNKNOWN` (no fake harness) here, with or without this branch.
- `cli_jobs_online` `server_status_reports_job_caps_and_the_sandbox_warning` fails on this host (#559, host-dependent).

## Last verification
- `cargo test -p fin` with FIN_REQUIRE_SERVER=1: all green except #559; `plugin_command` and `rpc_contract` green after `pnpm --filter @finisher/fin-node build:test`.
- `cargo clippy -p fin -p fin-core --all-targets -- -D warnings`, `tsc --noEmit -p apps/finisherd`, vitest `test/agent-command-of.test.ts`, `node scripts/gates.mjs` (53/53): pass.
