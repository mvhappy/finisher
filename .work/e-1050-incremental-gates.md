# e-1050-incremental-gates

Goal: #1050 (test-speed Task 15): gates skip a step green at the same inputs; never in CI or the land check.
Status: scripts/gate-cache.mjs + tests; typecheck (not-rust) and rust-fmt (rust-fmt) declare narrower inputs.
Next step: no-cache baselines for the one-file TS/Rust changes, record in docs/engineering/test-speed.md and the plan, gates, submit.
Blockers/questions: none.
Last verification: node --test scripts/gate-cache.test.mjs scripts/gates.test.mjs scripts/gate-runner.test.mjs pass.
