# arch-323-error-catalogue

Goal: errors plan Task 1 (#323, arch D51): `fin-errors` crate, the exported catalogue
(`packages/contracts/errors.json`, `src/generated/errors.ts`), `error-catalogue.ts`, the ledger
history gate. No behaviour change.

Status: 1.1 done (ledger pinned, `ledger_holds` red).

Next step: 1.2 failing Rust tests, then the rows.

Blockers/questions:
- switch codes/mod.rs to the emitter once registries Task 2 lands

Last verification: `cargo test -p fin-errors`: `ledger_holds` fails "no row for ACCOUNT_CONFIRM_STALE" (expected).
