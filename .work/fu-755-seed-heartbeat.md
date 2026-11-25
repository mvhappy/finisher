# fu-755-seed-heartbeat
Goal: #755 seed_supersede keeps its lease on Windows under parallel tests.
Status: Env::advance_held waits for a due heartbeat; the four 61 s advances use it.
Next step: Windows run, review, land.
Blockers/questions: none.
Last verification: Windows 11, 2 parallel runs: seed_supersede 17, seed_supersede_light 14, compact 27, compact_unlocked 7, all pass; Linux same, clippy and fmt clean.
