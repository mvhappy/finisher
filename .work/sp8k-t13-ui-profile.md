# sp8k-t13-ui-profile (#922)

- **Goal:** Ship the `ui` conformance profile (`Profile::Ui`, 8K Task 13) in `fin-plugin-test`, with cross-platform process-tree cleanup through `fin_jobhost::ProcessTree`.
- **Status:** Verdict timing follows the judge's binding R1–R5 ruling (#922): read-time stamps, settle-then-decide on an observable reader-idle flag, exit as a sampled level. Every timing verdict is a seam test on a scripted link (`process/script.rs`); real-process tests are smoke tests. The Windows EOF test's helper scans its handles for every copy of the stdout pipe; the spawn path is unchanged and the test still fails honestly.
- **Next step:**
  - Windows: `cargo test -p fin-jobhost --lib a_live_child_closing_stdout_ends_it_in_eof`. Read the `handles naming the stdout pipe` lines in its panic message. Two copies before the close (one `std: false`) confirm the PARENT_PROCESS + STARTF_USESTDHANDLES duplicate hypothesis; then fix the spawn and have the helper assert one copy.
  - Windows: `cargo test -p fin-jobhost --lib` (`the_broker_keeps_no_copy_of_a_spawns_ends` too) and `cargo test -p fin-plugin-test --no-fail-fast`.
  - Windows: `hello_eof_respects_the_deadline` is ignored as "Node duplicates its stdio handles"; recheck that reason against the handle scan.
  - Linux: `cargo test -p fin-plugin-test` and `cargo test -p fin-jobhost --lib`.
- **Blockers:** None.
- **Last verification:** macOS: fin-plugin-test (three runs), fin-plugin-cli `test_cmd`, fin-jobhost, clippy `-D warnings` (host, and `x86_64-pc-windows-gnu` for fin-jobhost and fin-plugin-test with stub C headers for `ring`), fmt, file-size and private-door checks.
