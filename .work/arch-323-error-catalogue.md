# arch-323-error-catalogue

Goal: errors plan Task 1 (#323, arch D51): `fin-errors` crate, the exported catalogue
(`packages/contracts/errors.json`, `src/generated/errors.ts`), `error-catalogue.ts`, the ledger
history gate. No behaviour change.

Status: 1.1–1.6 done (crate, rows, export, ledger gate, generator, contracts outputs, spec notes). Verifying.

Next step: 1.7: `node scripts/gates.mjs`; hand to the coordinator for review.

Blockers/questions:
- switch codes/mod.rs to the emitter once registries Task 2 lands

Last verification: fin-errors tests and clippy; contracts tests 106 passed; check-generated-types and its test; check-error-ledger test.
