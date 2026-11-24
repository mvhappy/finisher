# arch-317-skew-rows (gates plan Task 6, #317, arch D49/D39)

## Goal
Rows S1-S4 (`harness/specs/skew.spec.ts`), `skew.ts`, `skew-writer.ts`, `skew-edits.json`,
`commitGuarded` (`src/session/write.ts`), `Session::writable()` (fin-wasm), `startHarness({dist, binaryDir})`, `probe()`.

## Status
- All built. S1, S3, S4 pass on the three shells; S2 rows are `test.fail` while the wire lacks the floor.

## Next step
- Coordinator: file the server-side floor issue (below); lift S2's `test.fail` once it lands.

## Blockers/questions
- `snapshot.get`'s project and `ops.subscribe` items carry no reader floor: an older client reads an additive server's data as breaking (S2 blocked).
- S2 asserts the server stores an older client's tx at its own version (plan); `ops/alias.rs` re-stamps it to SCHEMA_VERSION. Owner/plan to settle.
- S3's refusal comes from tx.commit's version check, not the client-op step (`upcast_client_tx` is used for plugins only).

## Last verification
- playwright specs/skew, 3 shells: 18 passed (6 expected failures: S2); cargo test -p fin-wasm ok; clippy fin-wasm clean.
