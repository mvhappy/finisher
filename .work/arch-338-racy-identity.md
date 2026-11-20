# arch-338-racy-identity

Goal: #338, a model file rewritten in the tick its identity was recorded is caught (no racy identity).
Status: built; red without the settle, green with it; review next.
Next step: build and run fin-node models tests (red on the old store, green with the settle; a --release loop), review, full set, land.
Blockers/questions: none.
Last verification: 2026-11-20 without the settle the new test fails (after_job Ok on a rewritten file); with it models 20/20 release and debug, the flaky test 30/30 in a release loop, clippy, fmt clean.
