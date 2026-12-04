# sp8k-t13-ui-profile (#922)

- **Goal:** Ship the `ui` conformance profile (`Profile::Ui`, 8K Task 13) in `fin-plugin-test` with server parity, bounded timeouts, and process-group cleanup.
- **Status:** Round-1 review fixes committed and pushed; awaiting test/clippy run and round-2 review.
- **Next step:** Run tests/clippy, fix any failures, complete round-2 review, and submit to the land queue.
- **Blockers:** None (Windows Job Object descendant kill in `fin-plugin-test` remains future work; Unix uses `setpgid` + `kill(-pgid, SIGKILL)`).
- **Last verification:** `cargo fmt --all --check`, `node scripts/check-file-size.mjs`, `node scripts/check-private-door.mjs` (test and clippy run deferred due to local build-lock queue).
