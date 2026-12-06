# sp9-t6-wasm-reads

## Goal
Sub-project 9, Task 6 (#1125): `fin-wasm` reads for a client store (`takeChanges`, `entitiesJson`,
`entitiesJsonByIds`).

## Status
- Built, reviewed and re-reviewed clean; merged with the integration branch; in the land queue.

## Next step
- After it lands: Task 9 (the client store) reads these calls; `entitiesJsonByIds` takes a partial ids map.

## Blockers/questions
- None.

## Last verification
- fin-wasm 207 tests, `parity.rs`, wasm size, clippy, fmt, generated types and the fast gates passed before
  the merge; the merge touched no file of this branch's area. Added cost per edit at 5,000 items: about 0.1 ms.
