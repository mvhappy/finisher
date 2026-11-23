# plug-451-artifact-schema

- Goal: #451 a pack declares the schema and kv of each artifact kind it makes; checked at install and commit (plan Task 14).
- Status: implemented test-first (subagent, checked); Codex review and full set running.
- Next step: act on review; land.
- Blockers/questions: none.
- Last verification: cargo test fin-schema-subset, fin-plugin-api, fin-node, fin-plugin-cli, fin-plugin-test 414 ok; clippy, fmt ok; analysis-api vitest 12/12; typecheck, file-size, generated types, sdk-surface ok.
