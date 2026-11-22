# plug-437-dev-revalidate

- Goal: #437 revalidate a developer plugin's manifest at activation; ask again if it changed (plan Task 9).
- Status: implemented; design decided (Fable); Codex review (gpt-6.2-sol): no blockers, optional findings fixed.
- Next step: full verification set when machine load allows, then land.
- Blockers/questions: none.
- Last verification: cargo test --workspace ok; clippy -D warnings ok; pnpm test 6253 passed, 2 errors from #397 (asset-url FileHandle, open); gates 49/50 (cargo deny: url advisory, #456); pnpm e2e ok; after re-merge: fin-node build, dev tests 17/17, e2e ok.
