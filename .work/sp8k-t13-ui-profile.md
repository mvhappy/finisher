# sp8k-t13-ui-profile (#922)

- **Goal:** Ship the `ui` conformance profile (`Profile::Ui`, 8K Task 13) in `fin-plugin-test` with server parity, single-deadline timeout enforcement, writer-queue backpressure, and cross-platform process-tree cleanup.
- **Status:** Codex round-3 findings fixed: compile error, Windows Job assigned before the worker runs (`fin_jobhost::ProcessTree`, raw pid/pgid helpers removed from the public API), deadline checked before every enqueue and in `hello` after EOF, descendant checks on every platform, start/cancel/shutdown queue-expiry tests.
- **Next step:** Linux land check (the `/proc` orphan checks and `ProcessTree` on Linux), then a Windows test run of `profile_ui_runtime` (only compile-checked so far); then the land queue.
- **Blockers:** None.
- **Last verification:** macOS: `cargo test -p fin-plugin-test` (twice), `fin-plugin-cli --test test_cmd`, `fin-jobhost --lib`, clippy `-D warnings`, `fmt --check`, file-size and private-door checks; `cargo check`/clippy for `x86_64-pc-windows-gnu` (with stub C headers for `ring`).
