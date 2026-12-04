# sp8k-t13-ui-profile (#922)

- **Goal:** Ship the `ui` conformance profile (`Profile::Ui`, 8K Task 13) in `fin-plugin-test`, with cross-platform process-tree cleanup through `fin_jobhost::ProcessTree`.
- **Status:** Verdict timing follows the judge's binding R1–R5 ruling (#922) and L2's round-11 rulings (the cutoff after a cancel is `min(D, L)`; a settle, warm or cold, is judged by exit status at its limit). C is the clock taken as the writer queue accepts the cancel. A warm settle drops `diag` and newer-minor types; only `ready`, a terminal event or the limit decide it. Every timing verdict is a seam test on a scripted link (`process/script.rs`); real-process tests are smoke tests that return without asserting when their scenario did not happen. Windows spawns inherit nothing (the broker's non-inheritable copies passed as `STARTUPINFO` std handles under `PROC_THREAD_ATTRIBUTE_PARENT_PROCESS`, no handle list); fin-jobhost and fin-plugin-test pass on Windows with it. The integration branch is merged in, so fin-workers compiles on Windows.
- **Next step:**
  - Windows: fin-workers' host Windows tests (`--test all host_windows`, `--test host_broker_windows`; they need the test-hooks `fin-workers`), which share `create_in_broker`.
  - Windows: `hello_eof_respects_the_deadline` is ignored as "Node duplicates its stdio handles"; recheck that reason now that the child holds one copy.
  - Linux: `cargo test -p fin-plugin-test` and `cargo test -p fin-jobhost --lib`.
  - Codex rule check of the round-12 fixes.
- **Blockers:** None.
- **Last verification:** macOS: fin-plugin-test (three runs), fin-plugin-cli `test_cmd`, fin-jobhost, `cargo check` of fin-plugin-test, fin-workers and fin-sandbox, clippy `-D warnings` (host, and `x86_64-pc-windows-gnu` for fin-jobhost, fin-plugin-test and fin-sandbox with stub C headers for `ring`), fmt, file-size, private-door and commit-message checks.
