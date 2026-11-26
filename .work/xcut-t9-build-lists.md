# xcut-t9-build-lists

## Goal
#230 plan Task 9 (`docs/superpowers/plans/2026-11-23-arch-registries.md`): per-crate clippy allow lists; e2e scenarios found by listing `scripts/e2e/` (Step 1 measured: the conflicts were in the list).

## Status
- Implemented and committed; not merged into sp4c-edit-breadth (the coordinator merges).

## Next step
- Re-review of the Task 9 review fixes (B1, O1-O5), then merge into sp4c-edit-breadth.

## Merge resolutions for other branches
- A branch that adds an entry to `scripts/clippy-allow.json` conflicts (modify/delete): drop the central file and add the entry to `crates/<crate>/clippy-allow.json`, path relative to the crate. The gate reports a returning central file (`CLIPPY_ALLOW_CENTRAL`).
- A branch that adds an e2e scenario to `scripts/e2e.mjs` (`Usage`, import, `SCENARIOS`, build line): take this side of `e2e.mjs` and add `export const SCENARIO = { order: <multiple of 10>, builds? }` above the new file's `run()` (an order another scenario has is fine: ties run by name).
- `home/u2-stage2` edits `scripts/e2e/history.mjs` at lines 125-200 only; this branch adds the declaration above `run()` (line ~15): no overlap.

## Blockers/questions
- none

## Last verification
- 2026-11-26 (after review fixes): `pnpm gates` all 57 passed; `pnpm test:gates` 938 pass, 2 fail, both `build-skew-next.test.mjs` (#780, macOS `/private/var` temp path; file untouched here).
