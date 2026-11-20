# arch-334-result-binding

- Goal: #334, the built-in loop's rebuild binds each tool result to its own call (by stored callId), so a provider id reused across replies keeps each result.
- Status: done; landing.
- Next step: land.
- Blockers/questions: none. Follow-up filed: #373 (recovered interrupted result rebuilt as {"ok":false}).
- Last verification (2026-11-20): after merging integration: cargo test --workspace --no-fail-fast (fin-workers sleep_echo_and_flood #348 only; the fin crate's tests pass once fin-node and its test build are current), clippy -D warnings ok, pnpm test (failures were EAGAIN/GPU load and fake CLIs missing; each passes on rerun), gates 42/42, e2e ok; after the last merge: builtin images/loop/compaction 90/90, gates 42/42.
