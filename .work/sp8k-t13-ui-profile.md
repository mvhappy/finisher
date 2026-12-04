# sp8k-t13-ui-profile (#922)

- **Goal:** Ship the `ui` conformance profile (`Profile::Ui`, 8K Task 13) in `fin-plugin-test`, with cross-platform process-tree cleanup through `fin_jobhost::ProcessTree`.
- **Status:** Codex round-7 findings fixed (Node probe through `ProcessTree`, hard per-call deadline in the drain, provisional `Event::Exited`); the Windows EOF test's helper now leaves its console first. None of the Windows-only changes has run on Windows yet.
- **Next step:**
  - Windows: `cargo test -p fin-jobhost --lib` (changed: `a_live_child_closing_stdout_ends_it_in_eof`; new: `the_broker_keeps_no_copy_of_a_spawns_ends`), `cargo test -p fin-plugin-test --no-fail-fast` (new: `the_version_probe_runs_the_batch_script_not_its_exe_sibling`, `the_version_probe_runs_a_batch_script`, `a_result_queued_across_the_cancel_checkpoint_is_recorded`).
  - Windows: if the EOF test still fails after `FreeConsole`, the console host is not the holder: find it with `handle.exe -a -p <pid>`.
  - Windows: `hello_eof_respects_the_deadline` is ignored as "Node duplicates its stdio handles"; recheck that reason against the console-host explanation.
  - Linux: `cargo test -p fin-plugin-test` and `cargo test -p fin-jobhost --lib`.
- **Blockers:** None.
- **Last verification:** macOS: fin-plugin-test (twice), fin-plugin-cli `test_cmd`, fin-jobhost, clippy `-D warnings` (host, and `x86_64-pc-windows-gnu` for fin-jobhost and fin-plugin-test with stub C headers for `ring`), fmt, file-size and private-door checks.
