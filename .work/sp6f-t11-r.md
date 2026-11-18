# sp6f-t11-r (6F Task 11: client session and capability URLs, fix round 1)

Goal: the Task 11 commit on the sp6f-r base, plus the fixes from its review.
Status: cherry-picked; review fixes 1-5 and the cheap optional ones committed with tests.
Next step: re-review, then merge into sp6f-r.
Blockers/questions: none.
Open: a deterministic REPLAY_FAILED that keeps re-snapshotting has no dedicated "stuck" event (the UI only sees repeated `snapshot` events with reason `replayFailed`).
Last verification: preview vitest (no global setup) 29 passed, 1 skipped; tsc for tsconfig.json and tsconfig.build.json; check-file-size; check-commit-messages.
