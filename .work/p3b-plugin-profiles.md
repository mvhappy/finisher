# p3b-plugin-profiles

Goal: 8L T9 (#942) file profile + example + e2e + docs; review round 1 fixes. 8K T13 (#922) ui profile (blocked).

Status: Task A done; review round 1 findings 1-6 fixed in b2c72f6f4..6d568acbb.

Next step: confirm the final heavy run (clippy, fin-plugin-test/cli tests, file vitest suites, e2e file-commands, gates); push.

Blockers/questions: Task B needs `plugin.ui.contributions` (#917) and the `plugin.ui` job kind with `ui.render` (#964).

Last verification: plugin-file-export.test.ts 34/34; ts-tools-subtitles 8/8; profile_file 5/5; fin-plugin-test unit 25/25; check-typecheck ok; gates --fast 36/36.
