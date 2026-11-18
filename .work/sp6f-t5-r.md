# sp6f-t5-r: pinned fonts for the browser (6F Task 5), rebuilt on sp6f-r

## Goal
`fonts.url` serves pinned font files (cache and font assets) through capability URLs; this branch
carries the task and fix rounds 1 and 2, cherry-picked onto `sp6f-r`.

## Status
- Fix round 2 (open and stat of a font asset timed with the copy, a late handle closed, a late
  copy stops at its next chunk) verified; the stat/late-open test split so each rig has its own
  project directory.

## Next step
- Review round 2, then land on `sp6f-r`.

## Blockers/questions
- None.

## Last verification
- fin-node `build` and `build:test`, finisherd typecheck, `cargo test -p fin-wasm`, `cargo clippy
  -p fin-wasm --all-targets -D warnings`, `cargo fmt --check`, core-types `generate` (no diff) pass.
- `font-url.test.ts` and `font-url-chain.test.ts`: 15/15 in 3 runs.
- With round 2's `font-stage.ts` reverted, its deadline tests fail; restored, they pass.
