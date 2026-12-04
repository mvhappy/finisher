# sp8k-t13-ui-profile (#922)

- **Goal:** Ship the `ui` conformance profile (`Profile::Ui`, 8K Task 13) in `fin-plugin-test` with server parity, single-deadline timeout enforcement, writer-queue backpressure, and cross-platform process-tree cleanup.
- **Status:** Round-2 review fixes committed and pushed (`Cargo.lock`, Unix `WNOWAIT` + `kill_pgid`, Windows `KillJob` via `fin-jobhost`, `Sent::TimedOut` without seq gaps, single render deadline through `hello`, valid progress-spam + self-exiting timeout fixtures); awaiting remote test/clippy verification and final sign-off.
- **Next step:** Run tests/clippy remotely, complete final review, and submit to the land queue.
- **Blockers:** None.
- **Last verification:** `cargo fmt --all --check`, `cargo metadata --locked`, `node scripts/check-file-size.mjs`, `node scripts/check-private-door.mjs` (`heavy` cargo test/clippy did not start within 60 minutes due to local build-lock queue).
