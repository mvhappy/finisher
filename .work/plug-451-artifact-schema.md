# plug-451-artifact-schema

- Goal: #451 a pack declares the schema and kv of each artifact kind it makes; checked at install and commit (plan Task 14).
- Status: implemented test-first (subagent, checked); Codex review and full set running.
- Next step: act on review; land.
- Blockers/questions: none.
- Last verification: after re-merge: cargo test (5 crates) ok; clippy ok; fin-node build, analysis-api 12/12, typecheck ok; gates 49/50 (#456).
