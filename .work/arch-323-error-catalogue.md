# arch-323-error-catalogue

Goal: errors plan Task 1 (#323, arch D51): `fin-errors` crate, the exported catalogue
(`packages/contracts/errors.json`, `src/generated/errors.ts`), `error-catalogue.ts`, the ledger
history gate. No behaviour change.

Status: Task 1 implemented (1.1–1.6); awaiting coordinator review.

Next step: review; then the cargo steps of `node scripts/gates.mjs` on a host with 25 GB free.

Blockers/questions:
- switch codes/mod.rs to the emitter once registries Task 2 lands
- gates.mjs cargo steps (clippy disallowed-methods, wasm32 builds, cargo deny) not run: under 25 GB free

Last verification: fin-errors tests 7/7 and clippy clean; fin-core error tests and clippy; contracts tests 106/106; check-generated-types passes; gate tests 12/12; all 38 node steps of gates.mjs pass; fin-errors wasm32 build ok.
