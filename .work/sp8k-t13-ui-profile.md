# sp8k-t13-ui-profile (#922)

- **Goal:** Ship the `ui` conformance profile (`Profile::Ui`, 8K Task 13) in `fin-plugin-test`, with cross-platform process-tree cleanup through `fin_jobhost::ProcessTree`.
- **Status:** Codex round-6 findings fixed; the Windows spawn now goes through the spawn broker and has not run on Windows yet.
- **Next step:**
  - Windows: `cargo test -p fin-jobhost --lib` (new or changed: `concurrent_std_spawns_inherit_no_tree_pipe`, `a_live_child_closing_stdout_ends_it_in_eof`, `stdio_round_trips_and_ends_in_eof`, `the_childs_write_end_can_be_queried`, `exe_is_appended_as_std_does`; every tree test now spawns through the broker), `cargo test -p fin-jobhost --test resolve_cwd`, `cargo test -p fin-plugin-test --no-fail-fast`.
  - Linux: `cargo test -p fin-plugin-test` and `cargo test -p fin-jobhost --lib` (the `/proc` orphan checks and `ProcessTree` on Linux).
- **Blockers:** None.
- **Last verification:** macOS: fin-plugin-test (twice), fin-plugin-cli `test_cmd`, fin-jobhost, clippy `-D warnings` (host, and `x86_64-pc-windows-gnu` for fin-jobhost and fin-plugin-test with stub C headers for `ring`), fmt, file-size and private-door checks.
