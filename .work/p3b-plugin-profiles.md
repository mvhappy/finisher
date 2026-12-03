# p3b-plugin-profiles

Goal: two tasks in one branch. A) #942 [8L T9] the `file` profile, example, e2e, docs. B) #922 [8K T13] the `ui` conformance profile.
Status:
- A: code written, NOT yet compiled or run (no builds before 01:00 CET): `profiles/file.rs`, `Profile::File`, `JobBody::File`, `Calls.no_egress`, report types, tests `tests/profile_file.rs`, fixture `tests/fixtures/ts-file-bad`, example `ts-tools` import-srt/export-vtt, spec edits (committed).
- A: `scripts/e2e/file-commands.mjs` not written yet.
- B: not started (needs 8K Task 7 `plugin.ui.contributions`, #917; check `git fetch origin && git merge origin/sp4c-edit-breadth` if missing).
Next step: after 01:00 CET `export CARGO_TARGET_DIR=~/.cache/fin-targets/p3b-profiles; node scripts/dev/target-handoff.mjs`, then `heavy cargo test -p fin-plugin-test --test profile_file`, fix, write e2e, commit `test(plugins): file profile, example and e2e` (Task: #942).
Blockers/questions: none.
Last verification: none yet.
