# arch-317-skew-rows (gates plan Task 6, #317, arch D49/D39)

## Goal
Rows S1-S4 (`harness/specs/skew.spec.ts`), `skew.ts`, `skew-writer.ts`, `skew-edits.json`,
`commitGuarded` (`src/session/write.ts`), `Session::writable()` (fin-wasm), `startHarness({dist, binaryDir})`, `probe()`.

## Status
- Fixture options landed (`startHarness`, `openHarness`).

## Next step
- fin-wasm writable() and the tolerant client read; commitGuarded; rows.

## Blockers/questions
- The wire carries no reader floor (snapshot.get project, ops.subscribe items): S2 cannot run additive.

## Last verification
- tsc -p packages/preview/tsconfig.harness.json: clean.
