# arch-338-racy-identity

Goal: #338, a model file rewritten in the tick its identity was recorded is caught (no racy identity).
Status: review fixes in (fallback wait, one deadline, injected-stamp tests, docs); re-review next.
Next step: build and run fin-node models tests (red on the old store, green with the settle; a --release loop), review, full set, land.
Blockers/questions: none.
Last verification: 2026-11-20 models 21/21 release and debug; the flaky test 30/30 in a release loop; clippy, fmt clean.
