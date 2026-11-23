# plug-439-snapshot-paths

- Goal: #439 leak 2: plugins read a redacted project (absolute paths become file names) and may not add or set absolute asset paths (plan Task 16).
- Status: implemented; Fable review (no blockers) and Codex review (5 blockers: error scrub, URL query, double update, log forms, d.ts size) fixed.
- Next step: gates, merge integration, land; a Codex re-review is optional (fixes are narrow and tested).
- Blockers/questions: owner question on #439 (relative paths with ..) open; kept as decided until answered. #511 open.
- Last verification: cargo test -p fin-core --test plugin_paths (8 ok), -p fin-plugin-test -p fin-node (ok), clippy -p fin-core -p fin-node -p fin-plugin-test -D warnings ok, finisherd vitest plugins-calls/commands 34/35 (retired_generation_call_fails (cold) needs the test-hooks addon: environment), finisherd typecheck ok.
