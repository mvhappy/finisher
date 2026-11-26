# fu-728-rest

Goal: finish #728's remaining items (transcript-driven edits, 8C Task 19 follow-ups).

Status: built and reviewed; merged home/sp4c-edit-breadth at 5242ad476; not landed (checks moved to worker1).
- remapAmbiguous floor CUT_FLOOR_MS = 40 (mutants killed); O2 and three resync blind spots kept with judge rulings (code docs, plan Task 19 notes, characterization tests).
- Stale #724 test fixed: cli_apply_paper binds `$cut1_0`.
- Integration regression fixed, UNVERIFIED: `millis` added to DETAIL_KEYS (PREVIEW_STALLED.millis from 7f6e49817 failed detail_keys_cover_the_catalogue).

Next step (worker1): init submodules; build fin-node (+ build:test, copy-workers); rerun `cargo test -p fin --test catalogue_details` and `-p fin-core --lib`; fetch, re-merge latest integration, rerun touched checks; land per brief; edit #728 body.

Blockers/questions:
- O4 (caption tracks from the same transcript don't follow a paper edit): owner choice; judge recommends no inferred following plus an echo naming unfollowed caption tracks.
- merge_source fix (merged and retyped block) needs a schema gate: owner.
- O3 reach half waits on 8C Tasks 17-run/18; #728 stays open for it.

Review: Opus reviewer, no blockers; should-fix (plan wording for untouching held words) and 3 nits all fixed in 4ceef6abd.

Last verification (before 5242ad476 merge): fin-core all tests pass; fin cli_transcript, cli_apply_paper (9/9 with server), catalogue_details pass; clippy -p fin-core -D warnings, fmt clean; pnpm regen clean; gates all 57 passed. After merge: transcript_captions, paper_edit, props_builders, cli_transcript, cli_apply_paper pass; catalogue_details failed on PREVIEW_STALLED.millis (fix above, not rerun).
