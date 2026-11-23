# plug-439-snapshot-paths

- Goal: #439 leak 2: plugins read a redacted project (absolute paths become file names) and may not add or set absolute asset paths (plan Task 16).
- Status: implemented; Fable review, Codex review and two Codex re-reviews' blockers fixed; Codex re-review 3 running.
- Next step: re-review 3; test-hooks addon build, then egress/review/errors/calls vitest; land.
- Blockers/questions: owner question on #439 (relative paths with ..) open; kept as decided until answered. #511 open; #531 (log scrub, best effort) filed.
- Last verification: cargo test -p fin-core --test plugin_paths (10 ok), -p fin-plugin-test -p fin-node ok, clippy (fin-core, fin-node, fin-plugin-test) ok; finisherd vitest plugins-calls/commands/reach 35/36 (retired_generation_call_fails needs the test-hooks addon); gates checked one by one: file-size, commit-messages, cloud-imports, typecheck, rust-fmt, strip-types, sdk-surface, pack-files, test-hooks, generated-types ok (full gates not run: disk 20 GB, wasm/workspace builds).
