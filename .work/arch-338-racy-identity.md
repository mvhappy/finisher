# arch-338-racy-identity

Goal: #338, a model file rewritten in the tick its identity was recorded is caught (no racy identity).
Status: reviewed twice (no blockers; should-fixes applied); full set next, then landing.
Next step: build and run fin-node models tests (red on the old store, green with the settle; a --release loop), review, full set, land.
Blockers/questions: none.
Last verification: 2026-11-20 models 21/21 release and debug (fake-clock settle tests); clippy, fmt clean.
