# sp8k-t2-vocab-expr (plan 8K Task 2, #912)

## Goal
Closed UI vocabulary, message keys, host context, live sources and the expression form
(fin-plugin-api `manifest/ui/{vocab,expr,context,surfaces,state,tables}.rs`,
`validate/ui/{surfaces,tree,messages}.rs`), the TS twin `packages/contracts/src/ui-expr.ts`,
the shared golden table `crates/fin-plugin-api/tests/data/ui-expr.json`, the `x-ui` export and
its mirror emitter `scripts/registries/ui-tables.mjs`.

## Status
- Tests and implementation written and pushed; Rust never compiled: the host heavy lock was
  held by other lanes for 3+ hours (two waits killed at their limits, 1 h and 2 h).
- `generated/ui-tables.ts` and the core-types regen (`UiTables`, `ExprOp`) are not generated yet.

## Next step
- Under heavy, with CARGO_TARGET_DIR=~/.cache/fin-targets/p3b-912: `cargo test -p fin-plugin-api
  --test ui_expr --test ui_vocab`, `pnpm regen` (commit the generated files), `cargo test` and
  `cargo clippy --all-targets -D warnings` for fin-plugin-api, the contracts vitest file
  `src/ui-expr.test.ts`, `node scripts/gates.mjs --fast`; fix what fails.

## Blockers/questions
- Host heavy lock contention (other lanes' long jobs); disk recovered to 33 GB.

## Last verification
- `node --test scripts/registries/ui-tables.test.mjs`: 2/2 pass.
