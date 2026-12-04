# sp8k-t13-ui-profile (#922)

- **Goal:** Ship the `ui` conformance profile (`Profile::Ui`, 8K Task 13) in `fin-plugin-test`, with cross-platform process-tree cleanup through `fin_jobhost::ProcessTree`.
- **Status:** Verdict timing follows the judge's binding R1–R5 ruling (#922) and L2's two round-11 rulings (a cancel never removes D: the cutoff after one is `min(D, L)`; a settle, warm or cold, is judged by exit status at its limit). Every timing verdict is a seam test on a scripted link (`process/script.rs`); real-process tests are smoke tests that return without asserting when their scenario did not happen. Windows spawns inherit nothing: the broker's non-inheritable copies of the pipe ends are passed as `STARTUPINFO` std handles under `PROC_THREAD_ATTRIBUTE_PARENT_PROCESS` (no handle list), so the child should hold one copy of each end.
- **Next step:**
  - Windows: `cargo test -p fin-jobhost --lib`. `a_live_child_closing_stdout_ends_it_in_eof` must pass (its helper exits 73 when a std pipe has more than one copy); `concurrent_std_spawns_inherit_no_tree_pipe`, `stdio_round_trips_and_ends_in_eof` and `the_broker_keeps_no_copy_of_a_spawns_ends` must stay green. If stdio breaks (no std-handle duplication without inheritance), fall back to keeping inheritance and closing the orphan copies in the suspended child.
  - Windows: `cargo test -p fin-plugin-test --no-fail-fast`, and fin-workers' Windows host tests (`--test all host_windows`, `--test host_broker_windows`; they need the test-hooks `fin-workers`), which share `create_in_broker`.
  - Windows: `hello_eof_respects_the_deadline` is ignored as "Node duplicates its stdio handles"; recheck that reason now that the child holds one copy.
  - Linux: `cargo test -p fin-plugin-test` and `cargo test -p fin-jobhost --lib`.
- **Blockers:** None.
- **Last verification:** macOS: fin-plugin-test (three runs), fin-plugin-cli `test_cmd`, fin-jobhost, clippy `-D warnings` (host, and `x86_64-pc-windows-gnu` for fin-jobhost and fin-plugin-test with stub C headers for `ring`), fmt, file-size and private-door checks.
