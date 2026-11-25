# arch-317-skew-rows (gates plan Task 6, #317, arch D49/D39)

## Goal
Rows S1-S4 (`harness/specs/skew.spec.ts`), `skew.ts`, `skew-writer.ts`, `skew-edits.json`,
`commitGuarded` (`src/session/write.ts`), `Session::writable()` (fin-wasm), `startHarness({dist, binaryDir})`, `probe()`.

## Status
- Built; merged Task 4 (schema 10, synthetic 11) and sp4c-edit-breadth. S1 keys on the pin: the schema-9 pin
  (strict reader) is asserted "update needed" once, final, server unharmed, a current client after. S3, S4,
  S1 and `s2_older_write_committed_at_server_version` pass on three shells.
- An older client's tx is committed at the server's version, floor unchanged (ops/alias.rs); specs say so.
- `check-skew-pin.mjs`: a pin at schema >= 10 must list `Session.writable` in its wasm seam.

## Next step
- Lift the `test.fail` marks (S2 additive, S2 partial, S1 additive branch) once `fu-637-floor-wire` lands.

## Blockers/questions
- `snapshot.get`'s project and `ops.subscribe` items carry no reader floor (#637 branch `fu-637-floor-wire`).
- Owner yes/no (#317 comment): D39 "older readers keep working" does not hold for the WASM client at 9 -> 10.
- Follow-up to file: inherited fin-node exports-pin typecheck failure (integration).
- Follow-up to file: skew in the other direction (a client ahead of its server), plan Task 6 design point 3.

## Last verification
- playwright specs/skew, 3 shells: 21 passed (9 expected failures: S2 additive, S2 partial); fin-wasm 106 passed;
  preview vitest 79/79; check-skew-pin test 23/23; gates 55/56 (TYPECHECK_FAILED packages/fin-node exports-pin:
  inherited from integration 80e42af28, fin-node identical there; unpinned exports of #527).
