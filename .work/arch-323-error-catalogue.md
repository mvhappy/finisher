# arch-323-error-catalogue

Goal: errors plan Task 1 (#323, arch D51): `fin-errors` crate, the exported catalogue
(`packages/contracts/errors.json`, `src/generated/errors.ts`), `error-catalogue.ts`, the ledger
history gate. No behaviour change.

Status: 1.1–1.3 done (crate, rows, export example, ledger gate). Next: generator, contracts.

Next step: 1.4 failing generator tests (drift, exitCodeOf parity), then 1.5.

Blockers/questions:
- switch codes/mod.rs to the emitter once registries Task 2 lands

Last verification: `cargo test -p fin-errors` 7 passed; clippy clean; wasm32 build ok; `node --test scripts/check-error-ledger.test.mjs` 7 passed.
