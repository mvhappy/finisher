# p3b-plugin-profiles

Goal: 8L T9 (#942) file profile + example + e2e + docs, and its review rounds. 8K T13 (#922) ui profile (blocked).

Status: Task A done; review rounds 1-6 fixed. Round 7 (Windows bench failures) fixed in the round-7 commit, Linux-verified; awaiting lane p3b's Windows run. Round 4 item 8 (recovery through service.ts's real bind wait in the restart rig) not done: needs the server's command registry and plugin tables wired as main.ts does.

Next step: fix whatever lane p3b's Windows run of the round-7 commit reports; pnpm gates and e2e file-commands on the final tree.

Blockers/questions: Task B needs `plugin.ui.contributions` (#917) and the `plugin.ui` job kind with `ui.render` (#964).

Last verification (round 7, Linux): cargo fmt --check; clippy -D warnings of fin-shm, fin-node, fin-plugin-test, fin-plugin-cli (also with test-hooks for fin-shm, fin-node); fin-shm clippy for x86_64-pc-windows-msvc (CARGO_FEATURE_PURE=1, also with test-hooks); cargo test of the four crates; finisherd typecheck; vitest of 12 plugin-file/media-export files 217 passed 1 skipped; restart file 3 more runs, 17 passed 1 skipped each. Windows: not run here (lane p3b's bench).
