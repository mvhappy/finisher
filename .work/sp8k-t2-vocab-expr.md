# sp8k-t2-vocab-expr (plan 8K Task 2, #912)

## Goal
Closed UI vocabulary, message keys, host context, live sources and the expression form
(fin-plugin-api `manifest/ui/{vocab,expr,context,surfaces,state,tables}.rs`,
`validate/ui/{surfaces,tree,messages}.rs`), the TS twin `packages/contracts/src/ui-expr.ts`,
the shared golden table `crates/fin-plugin-api/tests/data/ui-expr.json`, the `x-ui` export and
its mirror emitter `scripts/registries/ui-tables.mjs`.

## Status
- Tests and implementation written; Rust not yet compiled (host disk under 25 GB floor).
- `generated/ui-tables.ts` and core-types regen pending the cargo export.

## Next step
- When `df -h ~` shows >= 25 GB: `pnpm --filter @finisher/core-types generate`, `pnpm regen`,
  then cargo test/clippy for fin-plugin-api, the contracts vitest file, `node scripts/gates.mjs --fast`.

## Blockers/questions
- Host disk below 25 GB: builds held per the lane's rule.

## Last verification
- `node --test scripts/registries/ui-tables.test.mjs`: 2/2 pass.
