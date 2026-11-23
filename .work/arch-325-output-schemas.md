# arch-325-output-schemas

Goal: D54 Task 3 (#325): declared output schemas, checked in every CLI test, exported and drift-gated, with the untyped ratchet (`docs/superpowers/plans/2026-11-23-arch-fin-commands.md`). Stacked on `arch-325-command-ids` (Task 1, under review).

## Status
- Done: `registry_output` (Output, output_of, lines_of, check, export, fixtures); `output::begin` and the checked `ok`/`stream_line`; `fin schema <cmd> --output`, `fin schema --outputs`; `fin-outputs.json`; `untyped-outputs.txt`; `status`, `context`, `budget` typed; gate (drift, `UNTYPED_OUTPUT_ADDED`); spec and plan text.
- Done (review fixes): a union output declares `deprecated` on every object branch; `fin schema <alias> --output` says `deprecated: true` with the notice under `x-deprecated`; a command with no registry row under the check is `INTERNAL`.
- The output history differ is #541's (owner decision (c), 2026-11-23); not part of this task.
- Awaiting coordinator review and merge after `arch-325-command-ids`.

## Next step
- Coordinator: review, then merge after Task 1; this file is deleted by the merge commit.

## Blockers/questions
- `cli_jobs_online::server_status_reports_job_caps_and_the_sandbox_warning` fails on a host that can sandbox (`caps.sandboxed` true); it fails the same on `sp4c-edit-breadth` itself: pre-existing and host-dependent, not this branch's.

## Last verification (2026-11-23)
- After merging `sp4c-edit-breadth` (with #323) and `arch-325-command-ids`; both fin-node builds; `df -h` >= 25 GB not met (21-23 GB free, after cleaning this lane's own target dir).
- `cargo test -p fin --no-fail-fast` (FIN_REQUIRE_SERVER=1): 697 passed, 1 failed (the host-dependent sandbox test above).
- `cargo clippy -p fin --all-targets -- -D warnings`: clean.
- `node --test scripts/check-registry.test.mjs` (12), `node scripts/check-registry.mjs`: pass.
- `node scripts/gates.mjs`: 51 of 52; `check-clippy-config` fails on fin-node analysis tests from the integration branch (#549), not this branch.
