# 8i-t1-keys

## Goal
8I plan Task 1 (#891): the kernel key table and alias kinds in `fin-plugin-api::customise`, exported
as the schema's `x-customise`, mirrored by `scripts/registries/customise-keys.mjs` into
`packages/contracts/src/generated/customise-keys.ts` and `docs/reference/customise-keys.md`.

## Status
- Codex review (worker2): FIX. Blockers: alias targets must be qualified; transcribe lang 2-8 letters.
  Should-fix: drop invented model-id cap. Fixes committed UNBUILT (build hit 30 min limit under load).

## Next step
- Mac child (thread mcp:launch:2be2795c…) building, regen, pushing. Then: build and run `cargo test -p fin-plugin-api --test customise_keys` (tests updated first), clippy, fmt.
- `pnpm regen` (TS mirror and docs still say `[a-z]{2,3}`), node customise-keys test.
- Re-review the fix commit, then `land submit --lane l3 --task 891`.

## Blockers/questions
- None.

## Last verification
- cargo test -p fin-plugin-api: all pass (customise_keys 8/8); clippy -D warnings, fmt: clean.
- node customise-keys.test.mjs 4/4; pnpm regen clean fixpoint.
- gates: 58/60; check-native-deps and the media clippy step failed on submodule sources missing
  when they ran (filled in mid-run); native-deps passes on rerun, media clippy rerun timed out.
