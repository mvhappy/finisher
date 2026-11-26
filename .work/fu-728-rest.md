# fu-728-rest

Goal: finish #728's remaining items (transcript-driven edits, 8C Task 19 follow-ups).

Status: floor built (CUT_FLOOR_MS 40, mutants killed); O2 and the two-word resync residual kept with judge rulings in rerun.rs, resync_line.rs and the plan's Task 19 notes.

Next step: checks (fin-core, fin cli_transcript/cli_apply_paper/catalogue_details, pnpm regen, gates), Opus review, land when Gitea answers.

Blockers/questions:
- O4 (unlinked caption tracks follow a paper edit): owner choice; judge recommends no inferred following plus an echo naming unfollowed caption tracks.
- O3 reach half waits on 8C Tasks 17-run/18; #728 stays open for it.
- Gitea unreachable from this host: #728 body not reconciled.

Last verification: transcript_captions 31 passed; clippy -p fin-core -D warnings clean.
