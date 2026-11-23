# plug-447-handle-opens

- Goal: #447 handle opens under in/out refuse a link at any segment under the root (plan Task 11).
- Status: Codex review: 3 blockers fixed (raw names in remove; truncate after checks; Windows final links); re-check and full set running.
- Next step: act on review; land. Windows and macOS paths need a run on those hosts.
- Blockers/questions: none.
- Last verification: cargo test --workspace ok; clippy ok; pnpm test 6410 passed, 2 errors #397; gates 49/50 (#456); e2e ok. Windows/macOS paths not run (need those hosts).
