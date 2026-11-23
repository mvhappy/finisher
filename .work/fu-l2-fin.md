# fu-l2-fin

## Goal
Fix #477, #385, #386, #387 and #341 in the `fin` CLI, one commit per issue, onto `sp4c-edit-breadth`.

## Status
- All five issues fixed and committed (test-first); `sp4c-edit-breadth` merged in; pushed to home; not merged, issues still open.
- Opus review's two should-fix items done: #386 a keyed dry run adopting a commit drops its own font pins; #477 `headMoved` only for a local failure before sending (`Builder::refuse_behind`, `Builder::moved_or`, built lazily).
- After the merge, `project open --id`'s output is typed (`resolved: {dir} | {projectId}`).

## Next step
- Owner review of two calls: #387 keeps failing closed (`IDEM_KEY_REUSED {compared: false}`) instead of answering the commit; #341 adds `fin project open --id` and no `--json` flag.
- Merge into `sp4c-edit-breadth`, then close #477, #385, #386, #387, #341 citing the merge commit.
- #385 follow-up, left open: whether `argsHash` should cover file content for `caption.import` and `asset.add` (file a new issue if wanted).

## Blockers/questions
- `cli_jobs_online` `server_status_reports_job_caps_and_the_sandbox_warning` fails on this host (#559, host-dependent).
- `cli_output_schema` `exercised_invocations_pass_their_check` (from sp4c-edit-breadth) fails on a host without a GPU: its `look` row answers `GPU_UNAVAILABLE`; every other row passes. Needs a skip like `cli_render`'s (`FIN_REQUIRE_GPU`) or an issue.

## Last verification
- `cargo test -p fin --no-fail-fast` with FIN_REQUIRE_SERVER=1 after the merge: green except #559 and the GPU-less `look` row above.
- `cargo clippy -p fin -p fin-core --all-targets -- -D warnings`, `tsc --noEmit -p apps/finisherd`, vitest `test/agent-command-of.test.ts`, `node scripts/gates.mjs`: pass.
