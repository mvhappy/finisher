# 8i-t1-keys

## Goal
8I plan Task 1 (#891): the kernel key table and alias kinds in `fin-plugin-api::customise`, exported
as the schema's `x-customise`, mirrored by `scripts/registries/customise-keys.mjs` into
`packages/contracts/src/generated/customise-keys.ts` and `docs/reference/customise-keys.md`.

## Status
- Implemented and committed (`feat(plugin-api): the kernel key table and alias kinds`); awaiting review.

## Next step
- Controller review, then merge into integration.

## Blockers/questions
- Plan/code deviations listed in the implementer's report (x-customise export, `preset:` refs, defaults).

## Last verification
- cargo test -p fin-plugin-api: all pass (customise_keys 8/8); clippy -D warnings, fmt: clean.
- node customise-keys.test.mjs 4/4; pnpm regen clean fixpoint.
- gates: 58/60; check-native-deps and the media clippy step failed on submodule sources missing
  when they ran (filled in mid-run); native-deps passes on rerun, media clippy rerun timed out.
