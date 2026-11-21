# arch-338-racy-identity

Goal: #338, a model file rewritten in the tick its identity was recorded is caught (no racy identity).
Status: PAUSED (owner order, 2026-11-21 01:50 CET). Reviewed twice, no blockers left; pnpm test, e2e, clippy, gates 47/47 passed; cargo test --workspace still owed (cut by the timeout under load average ~70).
Next step: after the pause: cargo test --workspace, then land (detached merge, close #338, delete the branch).
Blockers/questions: none.
Last verification: 2026-11-20 models 21/21 release and debug (fake-clock settle tests); clippy, fmt clean.
