# plug-439-snapshot-paths

- Goal: #439 leak 2: plugins read a redacted project (absolute paths become file names) and may not add or set absolute asset paths (plan Task 16).
- Status: 16.1 tests and 16.2 implementation written (fin-core plugin_paths, fin-node napi, finisherd pin redacted); verifying.
- Next step: targeted cargo tests (fin-core plugin_paths, fin-node, fin-plugin-test), vitest calls/commands, typecheck; 16.3 specs; review.
- Blockers/questions: owner question on #439 (relative paths with ..) open; kept as decided until answered. #511 open. Codex review hit its usage limit; reviewer is Fable (fresh context).
- Last verification: none yet.
