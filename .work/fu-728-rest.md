# fu-728-rest

Goal: finish #728's remaining items (transcript-driven edits, 8C Task 19 follow-ups).

Status: floor built (CUT_FLOOR_MS 40, mutants killed); O2 and the three resync blind spots kept with judge rulings and characterization tests; Opus review findings fixed.

Next step: fin server tests (fin-node build), gates, merge integration, land.

Blockers/questions:
- O4 (unlinked caption tracks follow a paper edit): owner choice; judge recommends no inferred following plus an echo naming unfollowed caption tracks.
- O3 reach half waits on 8C Tasks 17-run/18; #728 stays open for it.
- merge_source fix (merged+retyped block) needs a schema gate: owner.

Last verification: fin-core all pass; fin cli_transcript, cli_apply_paper (9), catalogue_details pass with server; clippy, fmt clean.
