# arch-317-skew-rows (gates plan Task 6, #317, arch D49/D39)

## Goal
Rows S1-S4 (`harness/specs/skew.spec.ts`), `skew.ts`, `skew-writer.ts`, `skew-edits.json`,
`commitGuarded` (`src/session/write.ts`), `Session::writable()` (fin-wasm), `startHarness({dist, binaryDir})`, `probe()`.

## Status
- Built; merged Task 4 (schema 10, synthetic 11) and sp4c-edit-breadth with the reader floor on the wire (#637).
  S1 keys on the pin: the schema-9 pin (strict reader) is asserted "update needed" once, final, server unharmed,
  a current client after. All rows (S1-S4) pass on three shells; the no-floor `test.fail` marks are gone.
- An older client's tx is committed at the server's version, floor unchanged (ops/alias.rs); specs say so.
- `check-skew-pin.mjs`: a pin at schema >= 10 must list `Session.writable` in its wasm seam.

## Next step
- Review, then merge into sp4c-edit-breadth. S1's additive branch runs first with a pin at schema >= 10.

## Blockers/questions
- Owner yes/no (#317 comment): D39 "older readers keep working" does not hold for the WASM client at 9 -> 10.
- Follow-up to file: skew in the other direction (a client ahead of its server), plan Task 6 design point 3.

## Last verification
- playwright specs/skew, 3 shells: 21 passed, no expected failures; fin-wasm 107 passed (3 ignored);
  preview vitest 79/79; check-skew-pin test 23/23; gates 56/56 (after sp4c-edit-breadth 9071f089d, #696).
