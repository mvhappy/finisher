# plug-460-kind-case

- Goal: #460 two spellings of one pack kind never share a cache directory (plan Task 12).
- Status: implemented test-first (subagent, checked); Codex review and full set running.
- Next step: act on review; land.
- Blockers/questions: none.
- Last verification: cargo test --workspace ok; clippy ok; pnpm test 6410 passed, 2 errors #397; gates 49/50 (#456); e2e ok.
