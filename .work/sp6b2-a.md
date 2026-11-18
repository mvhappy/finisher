# sp6b2-a (6B-2 Batch A: Tasks 1 and 2)

Goal: Task 1 (pins, backend names, royalty-free gates, VP9 vectors, tracker), then Task 2 (trimmed cros-codecs copy).
Plan: docs/superpowers/plans/2026-11-17-sub-project-6b2-stateless-platform-codecs.md (revision 4).

Status: Tasks 1 and 2 committed and pushed; review findings (gates, CI step order, notices nits) fixed on top.
Next step: none for this branch; Task 3 starts from this head.
Blockers/questions: none.
Last verification: gates and test:gates run after the review fixes; the CI steps (release binaries, trim --verify) have not run in CI (paused).
Open: the copy's `[lints.rust.unexpected_cfgs]` block is left (removal needs a trim-script edit, outside the review's file list).
