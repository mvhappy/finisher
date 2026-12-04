# sp8k-t13-ui-profile (#922)

- **Goal:** Ship the `ui` conformance profile (`Profile::Ui`, 8K Task 13) in `fin-plugin-test`, with cross-platform process-tree cleanup through `fin_jobhost::ProcessTree`.
- **Status:** Codex round-5 findings fixed, plus the Windows stdio regression (our pipe ends were synchronous, while std's `Child*` types need asynchronous handles; pipes are now made as std's `Command` makes them). Not run on Windows yet.
- **Next step:**
  - Windows: run `cargo test -p fin-jobhost --lib` (new: `stdio_round_trips_and_ends_in_eof`, `a_batch_script_in_a_spaced_folder_gets_its_arguments_whole`, the env-block `ÉCHO` case), `cargo test -p fin-jobhost --test resolve_cwd` and `cargo test -p fin-plugin-test --no-fail-fast`.
  - If `ui_render_full_writer_queue_preserves_seq_on_cancel_grace` still fails on Windows, compare its pipe-capacity assumptions with the 64 KiB pipes.
  - Linux: run `cargo test -p fin-plugin-test` and `cargo test -p fin-jobhost --lib` (the `/proc` orphan checks and `ProcessTree` on Linux).
- **Blockers:** None.
- **Last verification:** macOS: fin-plugin-test (twice), fin-plugin-cli `test_cmd`, fin-jobhost `--lib` and `resolve_cwd`, clippy `-D warnings`, fmt, file-size and private-door checks; clippy for `x86_64-pc-windows-gnu` on fin-jobhost and fin-plugin-test (stub C headers for `ring`).
