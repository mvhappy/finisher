# xcut-230-payloads

## Goal
Task 5 of `docs/superpowers/plans/2026-11-23-arch-registries.md` (#230): `SAMPLE_PAYLOADS` split into
`apps/finisherd/test/support/payloads/<feature>.ts`, each typed over its feature's tags; `payloads.ts` is a hand spread.

## Status
- Pin committed, split committed (pin passed unchanged), pin deleted. Not merged.

## Next step
- Run the suites that import the payloads on a host with the fin-node native build (see Last verification).
- Merge into `sp4c-edit-breadth` when the integration owner takes it.

## Blockers/questions
- None.

## Last verification (2026-11-24)
- `pnpm --filter finisherd typecheck`: pass. Deleting one entry from `payloads/history.ts` fails there (TS2741).
- Pin `sample_payloads_pin` passed before and after the split (vitest without the cargo globalSetups).
- Gate scripts that run no cargo: all pass. Cargo-running gates (check-registry, test-hooks, rust-fmt, …) not run.
- Importing suites (chain, agent-rules, protocol, protected, …) not run: no fin-node native build here.
