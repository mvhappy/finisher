# arch-336-sweep-report

- Goal: #336, decide the lifetime of ended holders' plugin data: start-only removal kept, cost accepted, the start logs what it removed.
- Status: done; landing.
- Next step: land, close #336 as decided.
- Blockers/questions: none. `processes.ts` (parked file): one changed call and its import only.
- Last verification (2026-11-20): cargo test --workspace --no-fail-fast (fin-workers sleep_echo_and_flood #348 only), clippy -D warnings ok, cargo test -p fin ok, pnpm test (2 failures outside plugins, both pass on rerun), gates ok, e2e ok; after the re-review fixes and the last merge: plugin data/authority/host family 57/57, gates 47/47.
