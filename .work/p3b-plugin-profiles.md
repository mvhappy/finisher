# p3b-plugin-profiles

Goal: 8L T9 (#942) file profile + example + e2e + docs, and its review rounds. 8K T13 (#922) ui profile (blocked).

Status: Task A done; review rounds 1-3, round 4 (items 1-7) and round 4's second review (R1-R6) fixed and pushed. Round 4 item 8 (recovery through service.ts's real bind wait in the restart rig) not done: needs the server's command registry and plugin tables wired as main.ts does.

Next step: await review of round 4.

Blockers/questions: Task B needs `plugin.ui.contributions` (#917) and the `plugin.ui` job kind with `ui.render` (#964).

Last verification (at the round-4 head): fmt, clippy -D warnings (fin-shm, fin-node, fin-plugin-test, fin-plugin-cli; fin-shm for x86_64-pc-windows-msvc with blake3 pure), cargo test of those four, vitest 51 files 554 passed 1 skipped, e2e file-commands ok, pnpm gates 65/66 (check-test-waits fixed after, passes alone).
