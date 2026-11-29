# 8i-t1-keys

## Goal
8I plan Task 1 (#891): the kernel key table and alias kinds in `fin-plugin-api::customise`, exported
as the schema's `x-customise`, mirrored by `scripts/registries/customise-keys.mjs` into
`packages/contracts/src/generated/customise-keys.ts` and `docs/reference/customise-keys.md`.

## Status
- Tests written (Rust `tests/customise_keys.rs`, node `scripts/registries/customise-keys.test.mjs`).
- Emitter and Rust module written; schema export and regen pending.

## Next step
- Re-export from lib.rs, register the types, write `x-customise` in export_schema, `pnpm regen`.

## Blockers/questions
- none

## Last verification
- node customise-keys.test.mjs: 3 pass, 1 fail (tree schema lacks x-customise, expected).
