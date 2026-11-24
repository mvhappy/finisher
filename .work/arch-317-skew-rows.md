# arch-317-skew-rows (gates plan Task 6, #317, arch D49/D39)

## Goal
Rows S1-S4 (`harness/specs/skew.spec.ts`), `skew.ts`, `skew-writer.ts`, `skew-edits.json`,
`commitGuarded` (`src/session/write.ts`), `Session::writable()` (fin-wasm), `startHarness({dist, binaryDir})`, `probe()`.

## Status
- All built; merged Task 4 at schema 10 (real 9 -> 10 additive, synthetic 11). S3, S4 pass on three shells;
  S1 (additive branch) and S2 are `test.fail` while the wire lacks the floor.

## Next step
- Coordinator: file the server-side floor issue (below); lift the `test.fail` marks once it lands.

## Blockers/questions
- `snapshot.get`'s project and `ops.subscribe` items carry no reader floor: an older client reads an additive server's data as breaking (S2 blocked).
- S2 asserts the server stores an older client's tx at its own version (plan); `ops/alias.rs` re-stamps it to SCHEMA_VERSION. Owner/plan to settle.
- S3's refusal comes from tx.commit's version check, not the client-op step (`upcast_client_tx` is used for plugins only).

- S1 cannot pass for 9 -> 10 even with the floor: the pinned schema-9 client predates the tolerant
  client read (this branch). Owner: waive S1 for this step, or pin after this lands and wait for 10 -> 11.

## Last verification
- playwright specs/skew, 3 shells: 18 passed (9 expected failures: S1, S2); fin-wasm 106 passed;
  preview 79 passed; gates 56/56; fmt, tsc, clippy fin-wasm clean.
