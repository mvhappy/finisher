# 8i-t1-keys

## Goal
8I plan Task 1 (#891): the kernel key table and alias kinds in `fin-plugin-api::customise`, exported
as the schema's `x-customise`, mirrored by `scripts/registries/customise-keys.mjs` into
`packages/contracts/src/generated/customise-keys.ts` and `docs/reference/customise-keys.md`.

## Status
- Codex review (worker2): FIX. Blockers: alias targets qualified; transcribe lang 2-8 letters. Fixes built, regenerated and verified on the Mac.

## Next step
- Re-review the fix commits, then land --task 891.

## Blockers/questions
- None.

## Last verification
- Mac, head 8dcd8b6f2: cargo test -p fin-plugin-api all pass (customise_keys 8/8); clippy -D warnings clean;
  cargo fmt --check clean after one import wrap (1eb5469d8).
- pnpm regen changed the TS mirror, reference doc and core-types schema (8dcd8b6f2); second regen: no change.
- node --test scripts/registries/customise-keys.test.mjs: 4/4. Full gates not rerun here.
