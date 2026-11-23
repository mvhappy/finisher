# arch-323-error-catalogue

Goal: errors plan Task 1 (#323, arch D51): `fin-errors` crate, the exported catalogue
(`packages/contracts/errors.json`, `src/generated/errors.ts`), `error-catalogue.ts`, the ledger
history gate. No behaviour change.

Status: Task 1 implemented (1.1–1.6); review fixes S1–S7 applied; sp4c-edit-breadth merged in.

Next step: coordinator re-review of the fixes and the merge.

Blockers/questions:
- switch codes/mod.rs to the emitter once registries Task 2 lands
- gates.mjs cargo steps not run after the merge: 19 GB free on this host (under 25 GB)
- check-clippy-config fails on the merge, inherited from sp4c-edit-breadth (#549)

Last verification:
- a7817c0cb: the full `node scripts/gates.mjs` passed, 52 of 52.
- Review fixes S1–S7: fin-errors tests and clippy clean; gate tests (error ledger, wasm deps,
  generated types, generate-errors) pass; contracts tests 106/106; check-generated-types and
  check-error-ledger pass.
- After the sp4c-edit-breadth merge: node steps of gates.mjs 37 of 38 (check-clippy-config,
  #549); fin-errors tests and contracts tests 106/106 still pass.
