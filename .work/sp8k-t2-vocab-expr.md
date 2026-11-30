# sp8k-t2-vocab-expr (plan 8K Task 2, #912)

## Goal
Closed UI vocabulary, message keys, host context, live sources and the expression form
(fin-plugin-api `manifest/ui/*`, `validate/ui/*`), the TS twin `packages/contracts/src/ui-expr.ts`,
the golden table `crates/fin-plugin-api/tests/data/ui-expr.json`, the `x-ui` export and its
mirror `scripts/registries/ui-tables.mjs`.

## Status
- Review findings 1-12 addressed in code, tests and spec (fc §3.14, §5.3, §5.13; plan Decision 3
  now `slot.<qualified><pointer>`); first compile pending the heavy lock.

## Next step
- Under heavy (CARGO_TARGET_DIR=~/.cache/fin-targets/lane-p3b): `cargo test -p fin-plugin-api`,
  `pnpm regen` (commit `generated/ui-tables.ts`, `x-ui`, core-types `UiTables`/`ExprOp`/
  `ExprProblem`), clippy fin-plugin-api + fin-store, contracts vitest `src/ui-expr.test.ts`,
  `node scripts/gates.mjs --fast`; fix what fails.

## Blockers/questions
- Host heavy lock contention (other lanes' long jobs).

## Last verification
- `node --test scripts/registries/ui-tables.test.mjs`: 2/2 pass (before the review fixes).
