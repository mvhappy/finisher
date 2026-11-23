# arch-325-output-schemas

Goal: D54 Task 3 (#325): declared output schemas, checked in every CLI test, exported and drift-gated, with the untyped ratchet (`docs/superpowers/plans/2026-11-23-arch-fin-commands.md`). Stacked on `arch-325-command-ids` (Task 1, under review).

## Status
- Done: `registry_output` (Output, output_of, lines_of, check, export, fixtures); `output::begin` and the checked `ok`/`stream_line`; `fin schema <cmd> --output`, `fin schema --outputs`; `fin-outputs.json`; `untyped-outputs.txt` (162 ids); `status`, `context`, `budget` typed; gate (drift, `UNTYPED_OUTPUT_ADDED`); spec and plan text.
- Not built (owner pending): the output history differ (`OUTPUT_SCHEMA_BREAKING`, `OUTPUT_SCHEMA_UNCLASSIFIED`, `fin-output-breaks.json`); goes into #541 if Q12 covers it.

## Next step
- Run `node scripts/gates.mjs` on a host with >= 25 GB free; then coordinator review. Merge Task 1 review fixes in when told.

## Blockers/questions
- Owner: does Q12 also defer the output history differ to #541?
- `gates.mjs` not run: the build host fell to 8 GB free (limit 15 GB).
- `cli_jobs_online::server_status_reports_job_caps_and_the_sandbox_warning` fails on this host (`caps.sandboxed` true: the host can sandbox); a server value this branch does not touch.

## Last verification (2026-11-23)
- `cargo test -p fin` (FIN_REQUIRE_SERVER=1, both fin-node builds): 694 passed, 1 failed (the host-dependent test above).
- `cargo clippy -p fin --all-targets -- -D warnings`, `cargo fmt --check`: clean.
- `node --test scripts/check-registry.test.mjs` (12), `node scripts/check-registry.mjs`, `check-file-size`, `check-test-hooks`: pass.
