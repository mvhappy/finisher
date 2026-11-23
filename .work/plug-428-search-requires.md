# plug-428-search-requires

- Goal: #428 the signed TargetCustom carries `requires`; registry search marks packages this host would refuse (plan Task 10).
- Status: implemented; Codex review: 2 blockers fixed, re-checked (no blockers). Full set pending (load-gated).
- Next step: act on the review; land.
- Blockers/questions: none.
- Last verification: cargo test --workspace ok; clippy -D warnings ok; pnpm test 6279 passed, 2 errors from #397; gates 49/50 (#456 url advisory); e2e ok.
