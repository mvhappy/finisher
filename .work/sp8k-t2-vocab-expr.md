# sp8k-t2-vocab-expr (plan 8K Task 2, #912)

## Goal
Closed UI vocabulary, message keys, host context, live sources and the expression form
(fin-plugin-api `manifest/ui/*`, `validate/ui/*`), the TS twin `packages/contracts/src/ui-expr.ts`,
the golden table `crates/fin-plugin-api/tests/data/ui-expr.json`, the `x-ui` export and its
mirror `scripts/registries/ui-tables.mjs`.

## Status
- Review findings 1-12 addressed and verified; branch merged with integration (clean); ready for the lane to land.

## Next step
- Lane lands the branch (no open items in the branch).

## Blockers/questions
- None.

## Last verification
- `cargo test -p fin-plugin-api` 258 pass; clippy fin-plugin-api + fin-store `-D warnings` clean.
- `pnpm regen` is a fixpoint; contracts vitest `src/ui-expr.test.ts` 5/5; contracts `tsc --noEmit` clean.
- `node --test scripts/registries/ui-tables.test.mjs` 2/2; `node scripts/gates.mjs --fast` 32 passed.
