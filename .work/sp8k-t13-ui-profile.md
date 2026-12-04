# sp8k-t13-ui-profile (#922)

- **Goal:** Ship the `ui` conformance profile (`Profile::Ui`, 8K Task 13) in `fin-plugin-test`, with cross-platform process-tree cleanup through `fin_jobhost::ProcessTree`.
- **Status:** Codex round-9 findings fixed: a job's verdict counts only messages received (read from stdout) by its cutoff, the deadline or the cancel's limit; the drain keeps an item received after the exit grace instead of delivering it. Windows-only changes not yet run on Windows: `Child::kill` waits for an already-exiting process, and the EOF test's helper reports its handles, pipes and console.
- **Next step:**
  - Windows: `cargo test -p fin-jobhost --lib` (`the_broker_keeps_no_copy_of_a_spawns_ends`, `a_live_child_closing_stdout_ends_it_in_eof`). If the EOF test still fails, its panic message carries the helper's report and the tree's processes: read it before changing the spawn path.
  - Windows: `cargo test -p fin-plugin-test --no-fail-fast`.
  - Windows: `hello_eof_respects_the_deadline` is ignored as "Node duplicates its stdio handles"; recheck that reason against the EOF test's report.
  - Linux: `cargo test -p fin-plugin-test` and `cargo test -p fin-jobhost --lib`.
- **Blockers:** None.
- **Last verification:** macOS: fin-plugin-test (twice), fin-plugin-cli `test_cmd`, fin-jobhost, clippy `-D warnings` (host, and `x86_64-pc-windows-gnu` for fin-jobhost and fin-plugin-test with stub C headers for `ring`), fmt, file-size and private-door checks.
