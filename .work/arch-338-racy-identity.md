# arch-338-racy-identity

Goal: #338, a model file rewritten in the tick its identity was recorded is caught (no racy identity).
Status: PAUSED (owner order, 2026-11-21 01:50 CET). Reviewed twice, no blockers left; pnpm test, e2e, clippy passed; gates and cargo test --workspace were rerunning at the pause (earlier runs cut by load).
Next step: after the pause: read the last gates + cargo workspace results, then land (detached merge, close #338, delete the branch).
Blockers/questions: none.
Last verification: 2026-11-20 models 21/21 release and debug (fake-clock settle tests); clippy, fmt clean.
