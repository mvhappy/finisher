# p3b-plugin-profiles

Goal: two tasks in one branch. A) #942 [8L T9] the `file` profile, example, e2e, docs. B) #922 [8K T13] the `ui` conformance profile.
Status:
- A: docs committed (775fc10c6). Code written but NOT yet compiled or run (no builds before 01:00 CET): `profiles/file.rs`, `Profile::File`, `JobBody::File`, `Calls.no_egress`, report types, `tests/profile_file.rs`, fixture `tests/fixtures/ts-file-bad`, example `ts-tools` import-srt/export-vtt (`src/subtitles.ts`), `scripts/e2e/file-commands.mjs`.
- B: not started (needs 8K Task 7 `plugin.ui.contributions`, #917; if missing: `git fetch origin && git merge origin/sp4c-edit-breadth`).
Next step: after 01:00 CET `export CARGO_TARGET_DIR=~/.cache/fin-targets/p3b-profiles; node scripts/dev/target-handoff.mjs`; `heavy cargo test -p fin-plugin-test --test profile_file`; fix; `heavy pnpm e2e -- file-commands`; commit `test(plugins): file profile, example and e2e` (Task: #942).
Blockers/questions: none.
Last verification: none yet.
