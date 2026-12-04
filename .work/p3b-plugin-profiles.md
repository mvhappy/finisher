# p3b-plugin-profiles

Goal: 8L T9 (#942) file profile + example + e2e + docs, and its review rounds. 8K T13 (#922) ui profile (blocked).

Status: Task A done; review rounds 1-4 fixed. Round 5 (B1-B3, O1-O3, O6-O8) fixed in 00260ee16; O4, O5 rejected with reasons in that commit. Round 4 item 8 (recovery through service.ts's real bind wait in the restart rig) not done: needs the server's command registry and plugin tables wired as main.ts does.

Next step: e2e file-commands and the full `pnpm gates` on the round-5 head, then await review of round 5.

Blockers/questions: Task B needs `plugin.ui.contributions` (#917) and the `plugin.ui` job kind with `ui.render` (#964).

Last verification (round 5, 00260ee16): fmt, clippy -D warnings (fin-shm, fin-node, fin-plugin-test, fin-plugin-cli; fin-shm for x86_64-pc-windows-msvc, CARGO_FEATURE_PURE=1), cargo test of those four, finisherd typecheck, vitest of the 10 plugin-file/media-export files green (restart file 8/8 on the mid-copy tests). Windows only cross-clippied.
