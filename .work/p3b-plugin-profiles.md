# p3b-plugin-profiles

Goal: 8L T9 (#942) file profile + example + e2e + docs, and its review rounds. 8K T13 (#922) ui profile (blocked).

Status: Task A done; review rounds 1-5 fixed. Round 6 (7 optional items) all fixed in the round-6 commit; its full verification is incomplete (host out of disk). Round 4 item 8 (recovery through service.ts's real bind wait in the restart rig) not done: needs the server's command registry and plugin tables wired as main.ts does.

Next step: on a host with disk, finish round 6's verification: cargo test of fin-shm, fin-node, fin-plugin-test, fin-plugin-cli; host clippy of the same; e2e file-commands; pnpm gates. Then await review.

Blockers/questions: Task B needs `plugin.ui.contributions` (#917) and the `plugin.ui` job kind with `ui.render` (#964).

Last verification (round 6, final tree): fmt ok; fin-shm clippy for x86_64-pc-windows-msvc (CARGO_FEATURE_PURE=1) ok; finisherd typecheck ok; vitest of 12 plugin-file/media-export files 217 passed 1 skipped; restart file twice more, 17 passed 1 skipped each. Earlier the same round (before the removal-key fix and rustfmt): host clippy and cargo test of the four crates ok, e2e file-commands ok, gates 65/66 (rustfmt only, since fixed). Windows test commit_landed_windows only cross-clippied.
