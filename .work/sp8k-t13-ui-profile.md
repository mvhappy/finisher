# sp8k-t13-ui-profile (#922)

- **Goal:** Ship the `ui` conformance profile (`Profile::Ui`, 8K Task 13) in `fin-plugin-test`, with cross-platform process-tree cleanup through `fin_jobhost::ProcessTree`.
- **Status:** Codex round-4 findings fixed; open items below.
- **Next step:**
  - Windows: run `cargo test -p fin-jobhost --lib` and `cargo test -p fin-plugin-test --test profile_ui_runtime` (only type-checked so far).
  - Linux: run `cargo test -p fin-plugin-test` and `cargo test -p fin-jobhost --lib` (the `/proc` orphan checks and `ProcessTree` on Linux).
- **Blockers:** None.
- **Last verification:** macOS: fin-plugin-test (twice), fin-plugin-cli `test_cmd`, fin-jobhost `--lib`, clippy `-D warnings`, fmt, file-size and private-door checks; clippy for `x86_64-pc-windows-gnu` on fin-jobhost and fin-plugin-test (stub C headers for `ring`).
